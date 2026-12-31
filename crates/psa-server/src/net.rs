//! The team server on the network (#28), copied from Nummly's `net.rs` (#38, #35, #131) and
//! adapted: one data file instead of many companies, no languages, and the desktop app itself
//! can serve (sharing turned on) as well as the headless `psa-server`.
//!
//! Every connection is TLS 1.3. The server makes its own certificate the first time it runs and
//! prints its fingerprint. Each desktop has its own key and certificate, made on that computer;
//! the server answers only desktops enrolled with a one-time code (`devices`), and an unenrolled
//! desktop can do nothing but enrol. The code carries a check of the server's fingerprint, so on
//! the first connection the desktop takes the server's certificate only when the check matches,
//! and trusts that fingerprint for the address from then on (a changed certificate is refused).
//!
//! Inside TLS, each message is a 4-byte length and a JSON body. A desktop says hello with its
//! connection version and its client id; then it sends `{"id", "cmd", "args"}` and gets
//! `{"id", "ok"}` or `{"id", "err"}` back. The server also sends `{"event": "changed", "seq"}`
//! when someone else changed the data, so its screens refresh.
//!
//! A desktop that loses the connection connects again with the same client id (its sign-in is
//! kept) and sends the unanswered request again with the same id; the server answers a change
//! it already made from what it kept, so nothing is done twice. A sign-in belongs to the
//! computer that made it: the same client id from another computer's certificate is refused.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, DistinguishedName, ServerConfig, ServerConnection, SignatureScheme, StreamOwned};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::{devices, Server, R as Out};

/// The connection version this PSA speaks.
pub const PROTOCOL: u64 = 1;
/// The oldest desktop connection version the server still answers.
pub const MIN_PROTOCOL: u64 = 1;
/// The port a team server listens on unless told otherwise (Nummly uses 47310).
pub const DEFAULT_PORT: u16 = 47_320;
const MAX_FRAME: usize = 64 * 1024 * 1024;
/// The largest message from a desktop the server has not identified yet (its hello, an
/// enrolment code): small, so an unknown computer cannot make the server hold big buffers
/// (security review F11).
const MAX_FRAME_UNKNOWN: usize = 64 * 1024;
/// How long a connection waits for the other side during the handshake and hello.
const HANDSHAKE: Duration = Duration::from_secs(10);
/// The whole of the TLS handshake and the hello must be done within this, however slowly the
/// other side trickles bytes in (security review F11).
const HELLO_DEADLINE: Duration = Duration::from_secs(15);
/// An unenrolled desktop has this long to enrol before it is cut off.
const ENROL_DEADLINE: Duration = Duration::from_secs(60);
/// Connections the office server keeps at once, in all and from one address (security review
/// F11; proposed defaults, C116: a small office has a handful of computers, each with one
/// connection and a reconnect or two).
pub const MAX_CONNECTIONS: usize = 64;
pub const MAX_PER_ADDRESS: usize = 16;
/// How often a connection's own thread looks for something to send between reads.
const TICK: Duration = Duration::from_millis(10);
/// How often the office server looks for sign-ins left unused too long.
const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// The name both sides use inside TLS; trust comes from the fingerprint, not the name.
const SERVER_NAME: &str = "psa-server";

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// rustls' ring backend: no post-quantum key exchange yet, but no C toolchain (cmake, NASM)
/// needed to build on Windows. Swapping to aws-lc-rs later changes only this line.
#[allow(deprecated)]
pub(crate) fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// A certificate's fingerprint as people compare it: the first 16 bytes of its SHA-256, in
/// groups of four.
pub fn fingerprint(der: &[u8]) -> String {
    let h = Sha256::digest(der);
    let hex: String = h.iter().take(16).map(|b| format!("{b:02X}")).collect();
    hex.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_string()).collect::<Vec<_>>().join(" ")
}

fn io_err(e: impl std::fmt::Display) -> io::Error {
    io::Error::other(e.to_string())
}

/// A key and self-made certificate kept in a folder: the server's, or a desktop's.
pub struct Identity {
    cert: CertificateDer<'static>,
    key: PrivateKeyDer<'static>,
    pub fingerprint: String,
    pub dir: PathBuf,
}

impl Identity {
    pub fn load_or_make(dir: &Path, stem: &str, name: &str) -> io::Result<Identity> {
        let (cp, kp) = (dir.join(format!("{stem}-cert.der")), dir.join(format!("{stem}-key.der")));
        if !(cp.exists() && kp.exists()) {
            std::fs::create_dir_all(dir)?;
            // P-256, named: rcgen 0.14 changed what its plain `generate` makes.
            let key = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).map_err(io_err)?;
            let cert = rcgen::CertificateParams::new(vec![name.to_string()]).map_err(io_err)?.self_signed(&key).map_err(io_err)?;
            write_private(&kp, &key.serialize_der())?;
            std::fs::write(&cp, cert.der())?;
        }
        // A key made by an earlier copy may have kept the folder's access list: tighten it.
        #[cfg(windows)]
        let _ = win_acl::only_me(&kp);
        let cert = CertificateDer::from(std::fs::read(&cp)?);
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(std::fs::read(&kp)?));
        Ok(Identity { fingerprint: fingerprint(&cert), cert, key, dir: dir.to_path_buf() })
    }

    /// The server's identity, in its settings folder.
    pub fn server(config: &Path) -> io::Result<Identity> {
        Self::load_or_make(config, "server", SERVER_NAME)
    }

    /// This desktop's identity and the servers it trusts, in its settings folder.
    pub fn desktop(config: &Path) -> io::Result<Identity> {
        Self::load_or_make(config, "device", "psa-desktop")
    }

    fn known_path(&self) -> PathBuf {
        self.dir.join("known-servers.json")
    }

    /// The fingerprint this desktop trusts for a server address, if any.
    pub fn trusted(&self, address: &str) -> Option<String> {
        let t = std::fs::read_to_string(self.known_path()).ok()?;
        let m: serde_json::Map<String, Value> = serde_json::from_str(&t).ok()?;
        m.get(address.trim()).and_then(Value::as_str).map(String::from)
    }

    /// Trust this fingerprint for this address from now on.
    pub fn trust(&self, address: &str, fp: &str) -> io::Result<()> {
        let mut m: serde_json::Map<String, Value> = std::fs::read_to_string(self.known_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        m.insert(address.trim().to_string(), Value::String(fp.to_string()));
        std::fs::write(self.known_path(), serde_json::to_vec_pretty(&m)?)
    }
}

/// Write a private key so only the person running PSA can read it: mode 0600 on Unix; on
/// Windows the file gets its own access list with one entry, the current user (inherited
/// entries, such as Everyone or Users on a shared folder, are removed). The list is set on the
/// empty file before the key is written, so the key is never readable by others.
pub(crate) fn write_private(p: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(p)?;
        f.write_all(bytes)
    }
    #[cfg(windows)]
    {
        drop(std::fs::OpenOptions::new().write(true).create(true).truncate(true).open(p)?);
        win_acl::only_me(p)?;
        let mut f = std::fs::OpenOptions::new().write(true).truncate(true).open(p)?;
        f.write_all(bytes)
    }
    #[cfg(not(any(unix, windows)))]
    std::fs::write(p, bytes)
}

/// Windows: replace a file's access list with one entry giving the current user full control.
#[cfg(windows)]
mod win_acl {
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE};
    use windows_sys::Win32::Security::Authorization::{SetNamedSecurityInfoW, SE_FILE_OBJECT};
    use windows_sys::Win32::Security::{
        AddAccessAllowedAce, GetLengthSid, GetTokenInformation, InitializeAcl, TokenUser, ACCESS_ALLOWED_ACE, ACL, ACL_REVISION, DACL_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_ALL_ACCESS;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    pub fn only_me(p: &Path) -> io::Result<()> {
        unsafe {
            let mut token: HANDLE = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut len = 0u32;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
            // u64 words keep the buffer aligned for TOKEN_USER.
            let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
            let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
            CloseHandle(token);
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
            let size = std::mem::size_of::<ACL>() + std::mem::size_of::<ACCESS_ALLOWED_ACE>() - std::mem::size_of::<u32>() + GetLengthSid(sid) as usize;
            let mut acl = vec![0u64; size.div_ceil(8)];
            let acl_ptr = acl.as_mut_ptr() as *mut ACL;
            if InitializeAcl(acl_ptr, size as u32, ACL_REVISION) == 0 || AddAccessAllowedAce(acl_ptr, ACL_REVISION, FILE_ALL_ACCESS, sid) == 0 {
                return Err(io::Error::last_os_error());
            }
            let wide: Vec<u16> = p.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let r = SetNamedSecurityInfoW(
                wide.as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                acl_ptr,
                std::ptr::null(),
            );
            if r != ERROR_SUCCESS {
                return Err(io::Error::from_raw_os_error(r as i32));
            }
            Ok(())
        }
    }
}

// ---- Certificate checks ----

/// The desktop's check of the server: the fingerprint it trusts, or (first connection, #131
/// item 4) the server check inside an enrolment code; nothing else.
#[derive(Debug)]
struct PinnedServer {
    pinned: Option<String>,
    /// An enrolment code whose check must match the server's fingerprint (not trusted yet).
    code: Option<String>,
    seen: Mutex<Option<String>>,
    provider: Arc<CryptoProvider>,
}

impl ServerCertVerifier for PinnedServer {
    fn verify_server_cert(&self, end: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        let fp = fingerprint(end);
        *lk(&self.seen) = Some(fp.clone());
        let by_code = self.pinned.is_none() && self.code.as_deref().is_some_and(|c| devices::code_matches(c, &fp));
        if self.pinned.as_deref() == Some(fp.as_str()) || by_code {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("the server is not the one trusted".into()))
        }
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("only TLS 1.3 is used".into()))
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// The server's check of a desktop during TLS: it must prove it holds its key. Whether that
/// key is enrolled is checked right after, so an unenrolled desktop can still enrol.
#[derive(Debug)]
struct AnyDesktop {
    provider: Arc<CryptoProvider>,
}

impl ClientCertVerifier for AnyDesktop {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }
    fn verify_client_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: UnixTime) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }
    fn client_auth_mandatory(&self) -> bool {
        true
    }
    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Err(rustls::Error::General("only TLS 1.3 is used".into()))
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

// ---- Messages ----

pub fn write_frame(w: &mut impl Write, v: &Value) -> io::Result<()> {
    let body = serde_json::to_vec(v)?;
    let mut buf = Vec::with_capacity(body.len() + 4);
    buf.extend_from_slice(&(body.len() as u32).to_be_bytes());
    buf.extend_from_slice(&body);
    w.write_all(&buf)?;
    w.flush()
}

/// Messages arriving in pieces: reads with a short wait never lose half a message. `limit` is
/// the largest message taken.
struct Frames {
    buf: Vec<u8>,
    limit: usize,
}

impl Default for Frames {
    fn default() -> Self {
        Frames { buf: vec![], limit: MAX_FRAME }
    }
}

fn quiet(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted)
}

impl Frames {
    /// Read what has arrived (returns after the socket's read timeout if nothing has).
    fn fill(&mut self, r: &mut impl Read) -> io::Result<()> {
        let mut tmp = [0u8; 16 * 1024];
        match r.read(&mut tmp) {
            Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                self.buf.extend_from_slice(&tmp[..n]);
                Ok(())
            }
            Err(e) if quiet(&e) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn next(&mut self) -> io::Result<Option<Value>> {
        if self.buf.len() < 4 {
            return Ok(None);
        }
        let n = u32::from_be_bytes(self.buf[..4].try_into().unwrap()) as usize;
        if n > self.limit {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
        }
        if self.buf.len() < 4 + n {
            return Ok(None);
        }
        let v = serde_json::from_slice(&self.buf[4..4 + n]).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
        self.buf.drain(..4 + n);
        v.map(Some)
    }

    /// Wait for one whole message, up to `HANDSHAKE`.
    fn one(&mut self, r: &mut impl Read) -> io::Result<Value> {
        self.one_until(r, Instant::now() + HANDSHAKE)
    }

    /// Wait for one whole message, until `until`.
    fn one_until(&mut self, r: &mut impl Read, until: Instant) -> io::Result<Value> {
        loop {
            if let Some(v) = self.next()? {
                return Ok(v);
            }
            if Instant::now() > until {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.fill(r)?;
        }
    }
}

// ---- The server ----

/// A server listening on the network; `stop` closes the port and every connection.
pub struct Listening {
    pub address: SocketAddr,
    pub fingerprint: String,
    stop: Arc<AtomicBool>,
}

impl Listening {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag and lets go of the port.
        let mut a = self.address;
        if a.ip().is_unspecified() {
            a.set_ip(if a.is_ipv4() { std::net::Ipv4Addr::LOCALHOST.into() } else { std::net::Ipv6Addr::LOCALHOST.into() });
        }
        let _ = TcpStream::connect_timeout(&a, Duration::from_secs(1));
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Listen on `address` (such as 0.0.0.0:47320, or 127.0.0.1:0 for a free port on this computer),
/// serving in the background until `Listening::stop`. Nothing listens until this is called: a
/// desktop working alone opens no port.
pub fn listen(srv: Arc<Server>, address: &str) -> io::Result<Listening> {
    let l = TcpListener::bind(address)?;
    let addr = l.local_addr()?;
    let tls = tls_config(&srv)?;
    let fingerprint = Identity::server(&srv.config)?.fingerprint;
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    std::thread::spawn(move || serve(srv, l, tls, s2));
    Ok(Listening { address: addr, fingerprint, stop })
}

pub fn tls_config(srv: &Server) -> io::Result<Arc<ServerConfig>> {
    let id = Identity::server(&srv.config)?;
    let p = provider();
    let cfg = ServerConfig::builder_with_provider(p.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io_err)?
        .with_client_cert_verifier(Arc::new(AnyDesktop { provider: p }))
        .with_single_cert(vec![id.cert], id.key)
        .map_err(io_err)?;
    Ok(Arc::new(cfg))
}

/// Connections open now, in all and per address. A connection over either limit is closed
/// at once, before any TLS work.
#[derive(Default)]
struct Slots {
    total: usize,
    by_address: HashMap<std::net::IpAddr, usize>,
}

/// A connection's place in `Slots`, given back when the connection ends.
struct Slot {
    slots: Arc<Mutex<Slots>>,
    address: std::net::IpAddr,
}

impl Slot {
    fn take(slots: &Arc<Mutex<Slots>>, address: std::net::IpAddr) -> Option<Slot> {
        let mut g = lk(slots);
        let here = g.by_address.get(&address).copied().unwrap_or(0);
        if g.total >= MAX_CONNECTIONS || here >= MAX_PER_ADDRESS {
            return None;
        }
        g.total += 1;
        *g.by_address.entry(address).or_default() += 1;
        Some(Slot { slots: slots.clone(), address })
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut g = lk(&self.slots);
        g.total = g.total.saturating_sub(1);
        if let Some(n) = g.by_address.get_mut(&self.address) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                g.by_address.remove(&self.address);
            }
        }
    }
}

pub fn serve(srv: Arc<Server>, l: TcpListener, tls: Arc<ServerConfig>, stop: Arc<AtomicBool>) {
    // From here on desktops on the network work here: their sign-ins end when left unused.
    srv.office.store(true, Ordering::Relaxed);
    // Serving the network now: Level's webhook receiver may run while this lasts (#24).
    srv.serving.store(true, Ordering::Relaxed);
    // The server's own schedule: sign-ins left unused too long end even when their desktop
    // never asks again, whether or not any desktop is open.
    let weak = Arc::downgrade(&srv);
    let st = stop.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(SWEEP_EVERY);
        if st.load(Ordering::SeqCst) {
            break;
        }
        match weak.upgrade() {
            Some(s) => s.sweep_idle(),
            None => break,
        }
    });
    let slots = Arc::new(Mutex::new(Slots::default()));
    for stream in l.incoming().flatten() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Some(slot) = stream.peer_addr().ok().and_then(|a| Slot::take(&slots, a.ip())) else {
            // Too many connections: closed at once, nothing read.
            let _ = stream.shutdown(Shutdown::Both);
            continue;
        };
        let (srv, tls, stop) = (srv.clone(), tls.clone(), stop.clone());
        let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
        std::thread::spawn(move || {
            let _slot = slot;
            // Connections that break are written to the error log (#133 item 3), except the
            // ordinary ends: the desktop closing, or going quiet.
            if let Err(e) = handle(srv, tls, stream, stop) {
                if !matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::BrokenPipe) {
                    eprintln!("psa-server: the connection from {peer} broke: {e}");
                }
            }
        });
    }
    srv.serving.store(false, Ordering::Relaxed);
}

/// The time left until `deadline`, as a read timeout (never zero, which would mean no timeout).
fn left(deadline: Instant) -> io::Result<Duration> {
    let d = deadline.saturating_duration_since(Instant::now());
    if d.is_zero() {
        Err(io::ErrorKind::TimedOut.into())
    } else {
        Ok(d.max(Duration::from_millis(1)))
    }
}

/// Bytes read before a deadline: every read waits at most until it (a TLS handshake reads
/// through this, so a peer sending a byte at a time cannot keep it going for ever).
struct Until<'a> {
    tcp: &'a mut TcpStream,
    deadline: Instant,
}

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(Some(left(self.deadline)?))?;
        self.tcp.read(buf)
    }
}

impl Write for Until<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        left(self.deadline)?;
        self.tcp.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

/// The refusal for a desktop the server does not speak with, naming both versions.
pub fn version_refusal(theirs: Option<u64>) -> String {
    let server = env!("CARGO_PKG_VERSION");
    match theirs {
        Some(p) if p > PROTOCOL => format!("This team server (PSA {server}) is older than this desktop: it speaks connection version {PROTOCOL}, the desktop {p}. Update the team server."),
        _ => format!("This desktop is older than the team server (PSA {server}, connection version {PROTOCOL}). Update PSA on this computer."),
    }
}

/// A network desktop's own id: 32 hex digits, so it can never be the app's own (`LOCAL_CLIENT`).
fn client_ok(c: &str) -> bool {
    c.len() == 32 && c.bytes().all(|b| b.is_ascii_hexdigit())
}

fn handle(srv: Arc<Server>, tls: Arc<ServerConfig>, mut tcp: TcpStream, stop: Arc<AtomicBool>) -> io::Result<()> {
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(HANDSHAKE))?;
    tcp.set_write_timeout(Some(HANDSHAKE))?;
    let deadline = Instant::now() + HELLO_DEADLINE;
    let mut conn = ServerConnection::new(tls).map_err(io_err)?;
    while conn.is_handshaking() {
        conn.complete_io(&mut Until { tcp: &mut tcp, deadline })?;
    }
    tcp.set_read_timeout(Some(left(deadline)?.min(HANDSHAKE)))?;
    let device_fp = conn.peer_certificates().and_then(|c| c.first()).map(|c| fingerprint(c)).ok_or_else(|| io_err("no device certificate"))?;
    let mut s = StreamOwned::new(conn, tcp);
    // Small messages only until the desktop is known to be enrolled.
    let mut frames = Frames { buf: vec![], limit: MAX_FRAME_UNKNOWN };
    let hello = frames.one_until(&mut s, deadline)?;
    let client = hello.get("client").and_then(Value::as_str).unwrap_or("").to_string();
    let theirs = hello.get("protocol").and_then(Value::as_u64);
    if !theirs.is_some_and(|p| (MIN_PROTOCOL..=PROTOCOL).contains(&p)) {
        write_frame(&mut s, &json!({ "err": version_refusal(theirs) }))?;
        return Ok(());
    }
    if !client_ok(&client) {
        write_frame(&mut s, &json!({ "err": "This desktop did not say who it is in a way this server takes. Update PSA on this computer." }))?;
        return Ok(());
    }
    let device = devices::find(&srv.config, &device_fp);
    // A sign-in belongs to the computer that made it: another computer's certificate with the
    // same client id gets nothing of it.
    if let Some(d) = &device {
        if let Err(e) = srv.bind_device(&client, &d.name, &device_fp) {
            eprintln!("psa-server: refused {} using another computer's sign-in", d.name);
            write_frame(&mut s, &json!({ "err": e }))?;
            return Ok(());
        }
        if let Some(a) = &d.agent {
            srv.bind_agent(&client, a);
        }
        devices::seen(&srv.config, &device_fp);
    }
    write_frame(&mut s, &json!({ "hello": { "protocol": PROTOCOL, "min_protocol": MIN_PROTOCOL, "server": env!("CARGO_PKG_VERSION"), "enrolled": device.is_some() } }))?;
    if device.is_none() {
        // Not enrolled: the only thing this desktop can do is enrol, with a few tries, within
        // `ENROL_DEADLINE`.
        let until = Instant::now() + ENROL_DEADLINE;
        for _ in 0..5 {
            let req = frames.one_until(&mut s, until.min(Instant::now() + HANDSHAKE))?;
            let id = req.get("id").cloned().unwrap_or(Value::Null);
            if req.get("cmd").and_then(Value::as_str) != Some("enrol") {
                write_frame(&mut s, &json!({ "id": id, "err": NOT_ENROLLED }))?;
                continue;
            }
            let args = req.get("args").cloned().unwrap_or(Value::Null);
            let code = args.get("code").and_then(Value::as_str).unwrap_or("");
            match devices::redeem(&srv.config, code, &device_fp) {
                Ok(d) => {
                    write_frame(&mut s, &json!({ "id": id, "ok": d.name }))?;
                    return Ok(());
                }
                Err(e) => {
                    std::thread::sleep(Duration::from_millis(500));
                    write_frame(&mut s, &json!({ "id": id, "err": e }))?;
                }
            }
        }
        return Ok(());
    }
    frames.limit = MAX_FRAME;
    let mut marked = Instant::now();
    s.sock.set_write_timeout(None)?;
    let (tx, rx) = mpsc::channel::<crate::Event>();
    let serial = srv.subscribe(&client, tx);
    s.sock.set_read_timeout(Some(TICK))?;
    let result = (|| -> io::Result<()> {
        loop {
            if stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            while let Ok(e) = rx.try_recv() {
                write_frame(&mut s, &json!({ "event": "changed", "seq": e.seq }))?;
            }
            frames.fill(&mut s)?;
            while let Some(req) = frames.next()? {
                // A computer removed while connected is cut off at its next request.
                if devices::find(&srv.config, &device_fp).is_none() {
                    let id = req.get("id").cloned().unwrap_or(Value::Null);
                    write_frame(&mut s, &json!({ "id": id, "err": NOT_ENROLLED }))?;
                    return Ok(());
                }
                let id = req.get("id").and_then(Value::as_u64);
                let cmd = req.get("cmd").and_then(Value::as_str).unwrap_or("").to_string();
                let args = req.get("args").cloned().unwrap_or(Value::Null);
                if marked.elapsed() > Duration::from_secs(devices::SEEN_EVERY_SECS) {
                    devices::seen(&srv.config, &device_fp);
                    marked = Instant::now();
                }
                let before = srv.seq();
                let answer = srv.call(&client, id, &cmd, &args);
                if srv.drop_reply(srv.seq() != before) {
                    // Tests: the change is made but the answer is lost with the connection.
                    return Ok(());
                }
                let msg = match answer {
                    Ok(v) => json!({ "id": id, "ok": v }),
                    Err(e) => json!({ "id": id, "err": e }),
                };
                write_frame(&mut s, &msg)?;
            }
        }
    })();
    srv.unsubscribe(serial);
    let _ = s.sock.shutdown(Shutdown::Both);
    result
}

pub const NOT_ENROLLED: &str = "This computer is not enrolled with the team server. Ask someone who manages users for a code (Settings, Team server).";

// ---- The desktop ----

/// Why a desktop could not connect, in a form the screens can act on.
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectError {
    /// First connection without a code: show this fingerprint and ask whether it matches the server's.
    NewServer(String),
    /// The server's certificate is not the one trusted before.
    Changed { was: String, now: String },
    /// Trusted, but this desktop is not enrolled yet.
    NotEnrolled,
    /// The code's server check does not match the server reached: mistyped, or another computer
    /// is answering at that address.
    WrongServer,
    Failed(String),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::NewServer(fp) => write!(f, "This team server is new to this computer. Its fingerprint is {fp}: check it matches the one the server shows before trusting it."),
            ConnectError::Changed { was, now } => write!(f, "The team server's fingerprint has changed (it was {was}, it is now {now}). Ask whoever runs the server whether it was set up again; until then this computer does not connect."),
            ConnectError::NotEnrolled => f.write_str(NOT_ENROLLED),
            ConnectError::WrongServer => f.write_str("That code was not made by the server at this address. Check the address and the code."),
            ConnectError::Failed(e) => f.write_str(e),
        }
    }
}

type Pending = Arc<Mutex<HashMap<u64, mpsc::Sender<Out<Value>>>>>;
type Tls = StreamOwned<ClientConnection, TcpStream>;

struct Conn {
    out: mpsc::Sender<Value>,
    pending: Pending,
    alive: Arc<AtomicBool>,
}

fn unreachable(address: &str, why: impl std::fmt::Display) -> ConnectError {
    ConnectError::Failed(format!("Cannot reach the team server at {address} ({why})."))
}

/// How a desktop introduces itself: its client id and connection version.
#[derive(Clone, Debug)]
pub struct Hello {
    pub client: String,
    pub protocol: u64,
}

impl Hello {
    pub fn new() -> Hello {
        Hello { client: new_client_id(), protocol: PROTOCOL }
    }
}

impl Default for Hello {
    fn default() -> Self {
        Hello::new()
    }
}

/// TLS to the server, checked against the fingerprint this desktop trusts (or, with `code` and
/// nothing trusted yet, against the code's server check), then hello. Returns the stream, what
/// is already read, whether this desktop is enrolled, and the server's fingerprint.
fn handshake(address: &str, me: &Identity, hello: &Hello, code: Option<&str>) -> Result<(Tls, Frames, bool, String), ConnectError> {
    let addr = address.to_socket_addrs().map_err(|e| unreachable(address, e))?.next().ok_or_else(|| unreachable(address, "no such address"))?;
    let mut tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| unreachable(address, e))?;
    tcp.set_nodelay(true).ok();
    tcp.set_read_timeout(Some(HANDSHAKE)).ok();
    let p = provider();
    let pinned = me.trusted(address);
    let check = Arc::new(PinnedServer { pinned: pinned.clone(), code: code.map(str::to_string), seen: Mutex::new(None), provider: p.clone() });
    let cfg = ClientConfig::builder_with_provider(p)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|e| ConnectError::Failed(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(check.clone())
        .with_client_auth_cert(vec![me.cert.clone()], me.key.clone_key())
        .map_err(|e| ConnectError::Failed(e.to_string()))?;
    let mut conn = ClientConnection::new(Arc::new(cfg), ServerName::try_from(SERVER_NAME).unwrap()).map_err(|e| ConnectError::Failed(e.to_string()))?;
    while conn.is_handshaking() {
        if let Err(e) = conn.complete_io(&mut tcp) {
            return Err(match (lk(&check.seen).clone(), pinned) {
                (Some(_), None) if code.is_some() => ConnectError::WrongServer,
                (Some(now), None) => ConnectError::NewServer(now),
                (Some(now), Some(was)) if now != was => ConnectError::Changed { was, now },
                _ => unreachable(address, e),
            });
        }
    }
    let server_fp = lk(&check.seen).clone().unwrap_or_default();
    let mut s = StreamOwned::new(conn, tcp);
    write_frame(&mut s, &json!({ "protocol": hello.protocol, "client": hello.client })).map_err(|e| unreachable(address, e))?;
    let mut frames = Frames::default();
    let back = frames.one(&mut s).map_err(|e| unreachable(address, e))?;
    if let Some(e) = back.get("err").and_then(Value::as_str) {
        return Err(ConnectError::Failed(e.to_string()));
    }
    let enrolled = back["hello"]["enrolled"].as_bool().unwrap_or(false);
    Ok((s, frames, enrolled, server_fp))
}

/// Enrol this desktop with a code. When this address is not trusted yet, the server is taken
/// only if the code's server check matches its fingerprint, and is trusted from then on; when it
/// is trusted, a code made by another server is refused before it is sent.
pub fn enrol(address: &str, me: &Identity, code: &str) -> Result<String, ConnectError> {
    if devices::split(code).is_none() {
        return Err(ConnectError::Failed("A code is twelve letters and digits, such as ABCD-EFGH-JKLM.".into()));
    }
    let address = address.trim();
    if let Some(fp) = me.trusted(address) {
        if !devices::code_matches(code, &fp) {
            return Err(ConnectError::WrongServer);
        }
    }
    let (mut s, mut frames, enrolled, fp) = handshake(address, me, &Hello::new(), Some(code))?;
    if me.trusted(address).is_none() {
        me.trust(address, &fp).map_err(|e| ConnectError::Failed(e.to_string()))?;
    }
    if enrolled {
        return Ok(String::new());
    }
    write_frame(&mut s, &json!({ "id": 1, "cmd": "enrol", "args": { "code": code } })).map_err(|e| unreachable(address, e))?;
    let r = frames.one(&mut s).map_err(|e| unreachable(address, e))?;
    let _ = s.sock.shutdown(Shutdown::Both);
    match r.get("err").and_then(Value::as_str) {
        Some(e) => Err(ConnectError::Failed(e.to_string())),
        None => Ok(r["ok"].as_str().unwrap_or_default().to_string()),
    }
}

/// A desktop's connection to a team server. Calls wait for their answer; if the connection
/// breaks, the call connects again and sends the same request again.
pub struct Remote {
    pub address: String,
    /// The server's fingerprint, as trusted.
    pub fingerprint: String,
    me: Arc<Identity>,
    hello: Hello,
    next: AtomicU64,
    conn: Mutex<Option<Conn>>,
    on_event: Arc<dyn Fn(Value) + Send + Sync>,
}

pub fn new_client_id() -> String {
    use rand::RngExt;
    let n: u128 = rand::rng().random();
    format!("{n:032x}")
}

impl Remote {
    /// Connect now, so a wrong address, a new or changed server, or a missing enrolment is
    /// reported straight away.
    pub fn connect(address: &str, me: Arc<Identity>, on_event: Arc<dyn Fn(Value) + Send + Sync>) -> Result<Remote, ConnectError> {
        Self::connect_as(address, me, on_event, Hello::new())
    }

    pub fn connect_as(address: &str, me: Arc<Identity>, on_event: Arc<dyn Fn(Value) + Send + Sync>, hello: Hello) -> Result<Remote, ConnectError> {
        let address = address.trim().to_string();
        let r = Remote { fingerprint: me.trusted(&address).unwrap_or_default(), address, me, hello, next: AtomicU64::new(1), conn: Mutex::new(None), on_event };
        let c = r.open()?;
        *lk(&r.conn) = Some(c);
        Ok(r)
    }

    fn open(&self) -> Result<Conn, ConnectError> {
        let (s, frames, enrolled, _) = handshake(&self.address, &self.me, &self.hello, None)?;
        if !enrolled {
            return Err(ConnectError::NotEnrolled);
        }
        s.sock.set_read_timeout(Some(TICK)).map_err(|e| unreachable(&self.address, e))?;
        let pending: Pending = Default::default();
        let alive = Arc::new(AtomicBool::new(true));
        let (out, rx) = mpsc::channel::<Value>();
        let (p, a, ev) = (pending.clone(), alive.clone(), self.on_event.clone());
        std::thread::spawn(move || pump(s, frames, rx, p, a, ev));
        Ok(Conn { out, pending, alive })
    }

    pub fn call(&self, cmd: &str, args: Value) -> Out<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let msg = json!({ "id": id, "cmd": cmd, "args": args });
        let mut last = String::new();
        // Keep sending the same request while the server can be reached again: a lost answer
        // is answered from what the server kept, so trying again is always safe.
        let deadline = Instant::now() + Duration::from_secs(30);
        for attempt in 0u64.. {
            if attempt > 0 {
                if Instant::now() > deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis((50 * attempt).min(500)));
            }
            let rx = {
                let mut c = lk(&self.conn);
                if !c.as_ref().is_some_and(|c| c.alive.load(Ordering::SeqCst)) {
                    match self.open() {
                        Ok(n) => *c = Some(n),
                        // Not worth trying again: the person must act first.
                        Err(e @ (ConnectError::NotEnrolled | ConnectError::Changed { .. } | ConnectError::NewServer(_))) => return Err(e.to_string()),
                        Err(e) => {
                            last = e.to_string();
                            continue;
                        }
                    }
                }
                let conn = c.as_mut().unwrap();
                let (tx, rx) = mpsc::channel();
                lk(&conn.pending).insert(id, tx);
                if !conn.alive.load(Ordering::SeqCst) || conn.out.send(msg.clone()).is_err() {
                    lk(&conn.pending).remove(&id);
                    last = unreachable(&self.address, "the connection was lost").to_string();
                    continue;
                }
                rx
            };
            match rx.recv_timeout(Duration::from_secs(120)) {
                Ok(answer) => return answer,
                Err(_) => {
                    if let Some(c) = lk(&self.conn).as_ref() {
                        c.alive.store(false, Ordering::SeqCst);
                    }
                    last = unreachable(&self.address, "the connection was lost").to_string();
                }
            }
        }
        Err(last)
    }

    /// The desktop is closing: sign out on the server at once if the connection is up, waiting
    /// at most `wait` for the answer, never connecting again for it.
    pub fn sign_out_now(&self, wait: Duration) -> bool {
        let c = lk(&self.conn);
        let Some(conn) = c.as_ref().filter(|c| c.alive.load(Ordering::SeqCst)) else { return false };
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lk(&conn.pending).insert(id, tx);
        if conn.out.send(json!({ "id": id, "cmd": "sign_out", "args": null })).is_err() {
            return false;
        }
        let pending = conn.pending.clone();
        drop(c);
        let ok = matches!(rx.recv_timeout(wait), Ok(Ok(_)));
        lk(&pending).remove(&id);
        ok
    }

    /// This desktop's client id (the key of its sign-in on the server).
    pub fn client(&self) -> &str {
        &self.hello.client
    }
}

/// The connection's own thread: sends what calls queued, reads answers and events.
fn pump(mut s: Tls, mut frames: Frames, out: mpsc::Receiver<Value>, pending: Pending, alive: Arc<AtomicBool>, on_event: Arc<dyn Fn(Value) + Send + Sync>) {
    'run: loop {
        loop {
            match out.try_recv() {
                Ok(v) => {
                    if write_frame(&mut s, &v).is_err() {
                        break 'run;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => break 'run,
            }
        }
        if !alive.load(Ordering::SeqCst) || frames.fill(&mut s).is_err() {
            break;
        }
        loop {
            let msg = match frames.next() {
                Ok(Some(m)) => m,
                Ok(None) => break,
                Err(_) => break 'run,
            };
            if msg.get("event").is_some() {
                on_event(msg);
                continue;
            }
            let Some(id) = msg.get("id").and_then(Value::as_u64) else { continue };
            let answer = match msg.get("err").and_then(Value::as_str) {
                Some(e) => Err(e.to_string()),
                None => Ok(msg.get("ok").cloned().unwrap_or(Value::Null)),
            };
            if let Some(tx) = lk(&pending).remove(&id) {
                let _ = tx.send(answer);
            }
        }
    }
    alive.store(false, Ordering::SeqCst);
    let _ = s.sock.shutdown(Shutdown::Both);
    // Waiting calls wake up and send again on a new connection.
    lk(&pending).clear();
}

impl Drop for Remote {
    fn drop(&mut self) {
        if let Some(c) = lk(&self.conn).as_ref() {
            c.alive.store(false, Ordering::SeqCst);
        }
    }
}

/// Tests: trust a server and enrol this desktop with a code made on the server side, in one step.
pub fn trust_and_enrol(srv: &Server, address: &str, me: &Identity, name: &str) -> Result<(), ConnectError> {
    let fp = Identity::server(&srv.config).map_err(|e| ConnectError::Failed(e.to_string()))?.fingerprint;
    me.trust(address, &fp).map_err(|e| ConnectError::Failed(e.to_string()))?;
    let code = devices::new_code(&srv.config, name, "the server computer").map_err(ConnectError::Failed)?;
    enrol(address, me, &code).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a new identity is made of: a P-256 key, its name in the certificate, and the same
    /// identity when it is loaded again.
    #[test]
    fn a_new_identity_is_a_p256_certificate_that_is_kept() {
        let d = std::env::temp_dir().join(format!("psa-identity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let a = Identity::load_or_make(&d, "server", "psa-test-name").unwrap();
        let has = |x: &[u8], part: &[u8]| x.windows(part.len()).any(|w| w == part);
        // prime256v1, 1.2.840.10045.3.1.7
        assert!(has(&a.cert, &[0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07]));
        assert!(has(&a.cert, b"psa-test-name"));
        assert_eq!(Identity::load_or_make(&d, "server", "psa-test-name").unwrap().fingerprint, a.fingerprint);
        assert_eq!(a.fingerprint, fingerprint(&a.cert));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Windows: a private key's access list holds one entry, full control, and nothing inherited.
    #[cfg(windows)]
    #[test]
    fn a_private_file_is_left_to_its_owner_alone() {
        let p = std::env::temp_dir().join(format!("psa-acl-{}", std::process::id()));
        write_private(&p, b"first").unwrap();
        write_private(&p, b"second").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"second");
        let out = std::process::Command::new("icacls").arg(&p).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let entries: Vec<&str> = text.lines().filter(|l| l.contains(":(")).collect();
        assert!(entries.len() == 1 && entries[0].trim_end().ends_with(":(F)"), "{text}");
        let _ = std::fs::remove_file(&p);
    }

    /// Security review F11: before a desktop is known, a message announcing more than 64 KB is
    /// refused without waiting for (or keeping) its body; enrolled desktops keep the large limit.
    #[test]
    fn unknown_desktops_send_small_messages_only() {
        let mut f = Frames { buf: 100_000u32.to_be_bytes().to_vec(), limit: MAX_FRAME_UNKNOWN };
        assert!(f.next().is_err());
        let mut f = Frames { buf: 100_000u32.to_be_bytes().to_vec(), limit: MAX_FRAME };
        assert!(f.next().unwrap().is_none(), "waits for the rest");
        let body = br#"{"client":"x"}"#;
        let mut buf = (body.len() as u32).to_be_bytes().to_vec();
        buf.extend_from_slice(body);
        let mut f = Frames { buf, limit: MAX_FRAME_UNKNOWN };
        assert_eq!(f.next().unwrap().unwrap()["client"], "x");
    }

    /// At most `MAX_PER_ADDRESS` connections from one address and `MAX_CONNECTIONS` in all; a
    /// place is given back when its connection ends.
    #[test]
    fn connections_are_capped_in_all_and_per_address() {
        let slots = Arc::new(Mutex::new(Slots::default()));
        let a: std::net::IpAddr = "10.0.0.1".parse().unwrap();
        let mut held: Vec<Slot> = (0..MAX_PER_ADDRESS).map(|_| Slot::take(&slots, a).unwrap()).collect();
        assert!(Slot::take(&slots, a).is_none());
        held.pop();
        held.push(Slot::take(&slots, a).expect("a place given back"));
        let mut n = 2u8;
        while held.len() < MAX_CONNECTIONS {
            let ip = std::net::IpAddr::from([10, 0, 1, n]);
            while held.len() < MAX_CONNECTIONS && lk(&slots).by_address.get(&ip).copied().unwrap_or(0) < MAX_PER_ADDRESS {
                held.push(Slot::take(&slots, ip).unwrap());
            }
            n += 1;
        }
        assert!(Slot::take(&slots, "10.9.9.9".parse().unwrap()).is_none(), "the overall cap");
        drop(held);
        assert_eq!(lk(&slots).total, 0);
        assert!(lk(&slots).by_address.is_empty());
    }
}
