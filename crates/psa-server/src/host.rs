//! Where a desktop app's data is (#28), used by the desktop app: the server
//! inside the app on this computer's own data file (working alone, or shared with the team when
//! sharing is turned on), or a team server over the network. The shell owns only its window; every
//! screen request goes through `Host::call`, and who may do what is decided by the server
//! (`guard`). A desktop working alone opens no port.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::time::Duration;

use psa_store::psa_core::{Action, Permission};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::guard::Need;
use crate::net::{self, ConnectError, Identity, Listening, Remote};
use crate::{Server, TeamStatus, LOCAL_CLIENT};

type R<T> = Result<T, String>;

/// Where screen requests go now.
#[derive(Clone)]
pub enum Backend {
    /// This computer's own data file, through the server inside this app.
    Local(Arc<Server>),
    /// A team server.
    Team(Arc<Remote>),
    /// A team server chosen earlier that cannot be reached now. Nothing falls back to a file on
    /// this computer: in team mode the data lives only on the server.
    Unreached { address: String, why: String },
}

/// What this computer remembers about its mode (team.json in its settings folder, never in
/// the data file).
#[derive(Serialize, Deserialize, Default)]
struct TeamFile {
    /// The team server this computer works on, if any.
    server: Option<String>,
    /// Share this computer's data file with the team.
    sharing: bool,
    /// Sharing reaches this computer only (#131): agents here, nobody on the network.
    #[serde(default)]
    local_only: bool,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn read_team(config: &Path) -> TeamFile {
    std::fs::read_to_string(config.join("team.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_team(config: &Path, f: &TeamFile) {
    let _ = std::fs::create_dir_all(config);
    let _ = std::fs::write(config.join("team.json"), serde_json::to_vec_pretty(f).unwrap_or_default());
}

fn unreached_text(address: &str, why: &str) -> String {
    format!("Cannot reach the team server at {address}: {why} Try again, or choose Work on this computer only.")
}

/// The address others on the network use to reach this computer (the one it would use itself
/// to go out; nothing is sent).
fn lan_address() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:80").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

fn share_address(local_only: bool) -> String {
    let host = if local_only { "127.0.0.1" } else { "0.0.0.0" };
    std::env::var("PSA_SHARE_ADDRESS").ok().filter(|a| !a.trim().is_empty()).unwrap_or_else(|| format!("{host}:{}", net::DEFAULT_PORT))
}

/// An address typed without a port means the usual one.
fn with_port(address: &str) -> String {
    let a = address.trim();
    if a.contains(':') { a.to_string() } else { format!("{a}:{}", net::DEFAULT_PORT) }
}

const NOT_OWN_FILE: &str = "This computer works on a team server; only a computer working on its own file can share it.";

pub struct Host {
    backend: RwLock<Backend>,
    /// The server inside this app, opened the first time this computer works on its own file.
    local: Mutex<Option<Arc<Server>>>,
    data_dir: PathBuf,
    /// The sample build: a new, empty file gets the sample data. Never in PSA Live (#130).
    sample: bool,
    /// This computer's settings: team.json, its key and certificate, the servers it trusts, and
    /// (when sharing) the server's own certificate and enrolled computers.
    config: PathBuf,
    me: Arc<Identity>,
    sharing: Mutex<Option<Listening>>,
    problem: Mutex<Option<String>>,
    /// Someone else changed the data: the shell's screens read it again.
    changed: Arc<dyn Fn() + Send + Sync>,
}

impl Host {
    /// Nothing is opened or connected until `start`.
    pub fn new(data_dir: PathBuf, config: PathBuf, sample: bool, changed: impl Fn() + Send + Sync + 'static) -> R<Host> {
        let me = Arc::new(Identity::desktop(&config.join("device")).map_err(|e| format!("This computer's key could not be made or read: {e}"))?);
        Ok(Host {
            backend: RwLock::new(Backend::Unreached { address: String::new(), why: "starting".into() }),
            local: Mutex::new(None),
            data_dir,
            sample,
            config,
            me,
            sharing: Mutex::new(None),
            problem: Mutex::new(None),
            changed: Arc::new(changed),
        })
    }

    /// Choose the mode at start: the team server chosen earlier (or named in PSA_SERVER), else
    /// this computer's own file, shared if sharing was left on.
    pub fn start(&self) {
        let team = read_team(&self.config);
        let chosen = std::env::var("PSA_SERVER").ok().filter(|a| !a.trim().is_empty()).or(team.server);
        if let Some(address) = chosen {
            let b = match self.connect(&address) {
                Ok(r) => Backend::Team(r),
                Err(e) => Backend::Unreached { address, why: e.to_string() },
            };
            self.set_backend(b);
            return;
        }
        let local = self.local_server();
        self.set_backend(Backend::Local(local.clone()));
        if team.sharing {
            if let Err(e) = self.start_sharing(local, team.local_only) {
                *lk(&self.problem) = Some(e);
            }
        }
    }

    pub fn backend(&self) -> Backend {
        self.backend.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set_backend(&self, b: Backend) {
        *self.backend.write().unwrap_or_else(|p| p.into_inner()) = b;
    }

    /// The server inside this app, on this computer's data file (opened the first time it is
    /// needed; in the sample build a new, empty file gets the sample data). Its changes made by
    /// desktops on the network (when sharing) are reported to `changed`.
    fn local_server(&self) -> Arc<Server> {
        let mut l = lk(&self.local);
        if let Some(s) = l.as_ref() {
            return s.clone();
        }
        let s = Server::open(&self.data_dir, self.config.join("server"), self.sample);
        let (tx, rx) = mpsc::channel();
        s.subscribe(LOCAL_CLIENT, tx);
        let changed = self.changed.clone();
        std::thread::spawn(move || {
            while rx.recv().is_ok() {
                changed();
            }
        });
        *l = Some(s.clone());
        s
    }

    /// One screen request, to wherever the data is.
    pub fn call(&self, cmd: &str, args: Value) -> R<Value> {
        match self.backend() {
            Backend::Local(s) => s.call(LOCAL_CLIENT, None, cmd, &args),
            Backend::Team(r) => r.call(cmd, args),
            Backend::Unreached { address, why } => Err(unreached_text(&address, &why)),
        }
    }

    pub fn status(&self) -> TeamStatus {
        let device_fingerprint = self.me.fingerprint.clone();
        let problem = lk(&self.problem).clone();
        match self.backend() {
            Backend::Team(r) => TeamStatus { mode: "team".into(), addresses: vec![r.address.clone()], server_fingerprint: Some(r.fingerprint.clone()), device_fingerprint, problem, local_only: false },
            Backend::Unreached { address, why } => TeamStatus { mode: "team".into(), addresses: vec![address.clone()], server_fingerprint: self.me.trusted(&address), device_fingerprint, problem: Some(unreached_text(&address, &why)), local_only: false },
            Backend::Local(_) => match lk(&self.sharing).as_ref() {
                Some(l) => {
                    let port = l.address.port();
                    let mut addresses = vec![];
                    if l.address.ip().is_unspecified() {
                        if let Some(ip) = lan_address() {
                            addresses.push(format!("{ip}:{port}"));
                        }
                    } else {
                        addresses.push(l.address.to_string());
                    }
                    TeamStatus { mode: "sharing".into(), addresses, server_fingerprint: Some(l.fingerprint.clone()), device_fingerprint, problem, local_only: read_team(&self.config).local_only }
                }
                None => TeamStatus { mode: "solo".into(), addresses: vec![], server_fingerprint: None, device_fingerprint, problem, local_only: false },
            },
        }
    }

    fn connect(&self, address: &str) -> Result<Arc<Remote>, ConnectError> {
        let changed = self.changed.clone();
        let r = Remote::connect(address, self.me.clone(), Arc::new(move |_| changed()))?;
        Ok(Arc::new(r))
    }

    /// Work on the team server at `address` from now on, also after restarting. Nobody stays
    /// signed in to this computer's own file meanwhile, and sharing it stops.
    fn use_team(&self, address: &str) -> R<Value> {
        match self.connect(address) {
            Ok(r) => {
                if let Some(l) = lk(&self.local).as_ref() {
                    l.sign_out_client(LOCAL_CLIENT);
                }
                if let Some(l) = lk(&self.sharing).take() {
                    l.stop();
                }
                self.set_backend(Backend::Team(r));
                *lk(&self.problem) = None;
                write_team(&self.config, &TeamFile { server: Some(address.to_string()), ..Default::default() });
                Ok(json!({ "status": "connected" }))
            }
            Err(ConnectError::NewServer(fp)) => Ok(json!({ "status": "new_server", "fingerprint": fp })),
            Err(ConnectError::Changed { was, now }) => Ok(json!({ "status": "changed", "was": was, "now": now, "message": ConnectError::Changed { was: was.clone(), now: now.clone() }.to_string() })),
            Err(ConnectError::NotEnrolled) => Ok(json!({ "status": "enrol", "message": ConnectError::NotEnrolled.to_string() })),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Join a team server: with a code, this computer is enrolled first (the code also proves the
    /// server is the one that made it); without one, a computer already enrolled connects. The
    /// answer's "status" is "connected", "new_server", "changed" or "enrol".
    pub fn team_connect(&self, address: &str, code: Option<&str>) -> R<Value> {
        if address.trim().is_empty() {
            return Err("Enter the team server's address, such as 192.168.1.20:47320.".into());
        }
        let address = with_port(address);
        if let Some(code) = code.map(str::trim).filter(|c| !c.is_empty()) {
            net::enrol(&address, &self.me, code).map_err(|e| e.to_string())?;
        }
        self.use_team(&address)
    }

    /// The person compared the server's fingerprint and trusts it: then connect.
    pub fn team_trust(&self, address: &str, fingerprint: &str) -> R<Value> {
        let address = with_port(address);
        self.me.trust(&address, fingerprint).map_err(|e| e.to_string())?;
        self.use_team(&address)
    }

    /// Work on this computer's own file again (signed out on the team server first).
    pub fn team_leave(&self) -> TeamStatus {
        self.close();
        let local = self.local_server();
        local.sign_out_client(LOCAL_CLIENT);
        self.set_backend(Backend::Local(local));
        *lk(&self.problem) = None;
        write_team(&self.config, &TeamFile::default());
        self.status()
    }

    /// The app is closing: on a team server, sign out there, waiting a moment at most.
    pub fn close(&self) {
        if let Backend::Team(r) = self.backend() {
            r.sign_out_now(Duration::from_secs(2));
        }
    }

    /// Whether this computer's file may be shared or unshared now: it needs "Manage users" on
    /// that file.
    pub fn may_share(&self) -> R<()> {
        let local = lk(&self.local).clone();
        match local {
            None => Err(NOT_OWN_FILE.to_string()),
            Some(local) => local.require(LOCAL_CLIENT, Need::Can(Permission::Do(Action::ManageUsers))),
        }
    }

    fn start_sharing(&self, local: Arc<Server>, local_only: bool) -> R<()> {
        let mut g = lk(&self.sharing);
        if g.is_none() {
            let a = share_address(local_only);
            #[cfg(feature = "test-overrides")]
            let a = test_share::get(&self.config).unwrap_or(a);
            *g = Some(net::listen(local, &a).map_err(|e| format!("Could not share on {a}: {e}"))?);
        }
        Ok(())
    }

    /// Share this computer's data file with the team (the server inside this app starts listening
    /// on the network, or with `local_only` for programs on this computer only), or stop.
    pub fn sharing_set(&self, on: bool, local_only: bool) -> R<TeamStatus> {
        let local_only = on && local_only;
        let Backend::Local(local) = self.backend() else {
            return Err(NOT_OWN_FILE.into());
        };
        self.may_share()?;
        if on {
            self.start_sharing(local, local_only)?;
        } else if let Some(l) = lk(&self.sharing).take() {
            l.stop();
        }
        write_team(&self.config, &TeamFile { server: None, sharing: on, local_only });
        Ok(self.status())
    }
}

/// For tests only: what ending the app's process does to a computer that was sharing. The port
/// is let go of; what the computer is set to do is kept.
#[cfg(feature = "test-overrides")]
impl Host {
    pub fn test_exit(&self) {
        if let Some(l) = lk(&self.sharing).take() {
            l.stop();
        }
    }
}

/// For tests only: where a computer whose settings are in one folder shares, in place of
/// `PSA_SHARE_ADDRESS`.
#[cfg(feature = "test-overrides")]
pub mod test_share {
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static ADDRESSES: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);

    pub fn set(config: &Path, address: &str) {
        crate::lk(&ADDRESSES).get_or_insert_default().insert(config.to_path_buf(), address.to_string());
    }

    pub(super) fn get(config: &Path) -> Option<String> {
        crate::lk(&ADDRESSES).as_ref().and_then(|a| a.get(config).cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psa-host-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn host(name: &str) -> Host {
        let d = dir(name);
        let h = Host::new(d.clone(), d, false, || {}).unwrap();
        let local = h.local_server();
        h.set_backend(Backend::Local(local));
        h
    }

    #[test]
    fn sharing_with_this_computer_only_does_not_listen_on_the_network() {
        assert_eq!(share_address(true), "127.0.0.1:47320");
        assert_eq!(share_address(false), "0.0.0.0:47320");
        let old: TeamFile = serde_json::from_str(r#"{"server":null,"sharing":true}"#).unwrap();
        assert!(old.sharing && !old.local_only, "a file from before means the network, as it did");
    }

    #[test]
    fn the_mode_file_reads_back_and_a_missing_one_means_working_alone() {
        let d = dir("mode");
        let f = read_team(&d);
        assert!(f.server.is_none() && !f.sharing, "solo, not shared, by default");
        write_team(&d, &TeamFile { server: Some("10.0.0.5:47320".into()), ..Default::default() });
        assert_eq!(read_team(&d).server.as_deref(), Some("10.0.0.5:47320"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sharing_needs_someone_signed_in_who_manages_users() {
        let h = host("refused");
        assert!(h.sharing_set(true, true).unwrap_err().contains("Sign in first"));
        assert_eq!(h.status().mode, "solo");
        assert!(lk(&h.sharing).is_none(), "nothing listens");
    }

    #[test]
    fn a_computer_joins_with_a_code_and_leaves_again() {
        let server = host("server");
        let local = server.local_server();
        // Listening on a free port, as sharing does on the usual one.
        let listening = net::listen(local.clone(), "127.0.0.1:0").unwrap();
        let address = listening.address.to_string();
        let desk = host("desk");
        assert_eq!(desk.team_connect(&address, None).unwrap()["status"], "new_server", "nothing is trusted unasked");
        assert_eq!(desk.status().mode, "solo");
        let code = crate::devices::new_code(&server.config.join("server"), "Front desk", "test").unwrap();
        assert_eq!(desk.team_connect(&address, Some(&code)).unwrap()["status"], "connected");
        let s = desk.status();
        assert_eq!((s.mode.as_str(), s.server_fingerprint.as_deref()), ("team", Some(listening.fingerprint.as_str())));
        assert_eq!(read_team(&desk.config).server.as_deref(), Some(address.as_str()));
        assert!(desk.call("list_tickets", Value::Null).unwrap_err().contains("Sign in first"), "the team server's guard answers");
        assert!(desk.sharing_set(true, false).is_err() && desk.may_share().is_err());
        assert_eq!(desk.team_leave().mode, "solo");
        assert!(read_team(&desk.config).server.is_none());
        listening.stop();
        for d in [&server.config, &desk.config] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
