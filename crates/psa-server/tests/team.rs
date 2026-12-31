//! Team mode over real sockets (#28): enrolment and trust, the role guard on the server, change
//! events to the other desktop, cut-off computers, encryption seen on the wire, the headless
//! binary, and nothing done twice when answers are lost.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use psa_server::net::{self, ConnectError, Hello, Identity, Remote};
use psa_server::psa_store::{now, Desk};
use psa_server::{devices, Server};
use serde_json::{json, Value};

const PW: &str = "team-test-password";

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("psa-team-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sample(name: &str) -> Arc<Server> {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(40, now()).unwrap();
    d.set_sample_password(PW, now()).unwrap();
    Server::new(d, "memory".into(), dir(name).join("server"), None)
}

fn desktop(name: &str) -> Arc<Identity> {
    Arc::new(Identity::desktop(&dir(name)).unwrap())
}

fn quiet() -> Arc<dyn Fn(Value) + Send + Sync> {
    Arc::new(|_| {})
}

fn join(srv: &Server, addr: &str, me: &Arc<Identity>, name: &str) -> Remote {
    let code = devices::new_code(&srv.config, name, "test").unwrap();
    net::enrol(addr, me, &code).unwrap();
    Remote::connect(addr, me.clone(), quiet()).unwrap()
}

fn sign_in(r: &Remote, user: &str) {
    r.call("sign_in", json!({ "username": user, "password": PW })).unwrap();
}

fn err_has(r: Result<Value, String>, words: &str) -> bool {
    matches!(&r, Err(e) if e.contains(words))
}

#[test]
fn two_desktops_join_sign_in_and_each_gets_what_its_role_allows() {
    let srv = sample("roles");
    let l = net::listen(srv.clone(), "127.0.0.1:0").unwrap();
    let addr = l.address.to_string();
    let tech = desktop("roles-tech");
    // Before enrolling, nothing is trusted: the desktop is shown the fingerprint and stops.
    match Remote::connect(&addr, tech.clone(), quiet()) {
        Err(ConnectError::NewServer(fp)) => assert_eq!(fp, l.fingerprint),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("connected without being trusted"),
    }
    let a = join(&srv, &addr, &tech, "Tech desk");
    assert_eq!(tech.trusted(&addr).as_deref(), Some(l.fingerprint.as_str()), "trusted from the code's check");
    let fin = desktop("roles-fin");
    let (tx, rx) = mpsc::channel();
    let tx = Mutex::new(tx);
    let code = devices::new_code(&srv.config, "Finance desk", "test").unwrap();
    net::enrol(&addr, &fin, &code).unwrap();
    let b = Remote::connect(&addr, fin.clone(), Arc::new(move |v| { let _ = tx.lock().unwrap().send(v); })).unwrap();

    assert!(err_has(a.call("list_clients", json!({ "text": "" })), "Sign in first"), "nothing before sign-in");
    sign_in(&a, "robin");
    sign_in(&b, "skyler");
    while rx.try_recv().is_ok() {}
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 5 });
    assert!(a.call("list_tickets", q.clone()).is_ok());
    assert!(err_has(b.call("list_tickets", q), "Tickets: view"), "Finance is refused tickets on the server");
    assert!(err_has(a.call("invoices", json!({ "clientId": null, "state": null })), "Invoices: view"));
    assert!(b.call("invoices", json!({ "clientId": null, "state": null })).is_ok());

    // A change on one desktop reaches the other as an event, and its next read shows it.
    a.call("add_client", json!({ "name": "Harbour Team Ltd", "phone": "555-0100" })).unwrap();
    let ev = rx.recv_timeout(Duration::from_secs(5)).expect("the other desktop hears of the change");
    assert_eq!(ev["event"], "changed");
    let clients = b.call("list_clients", json!({ "text": "Harbour" })).unwrap();
    assert_eq!(clients[0]["name"], "Harbour Team Ltd");
    drop(l);
}

#[test]
fn a_code_from_another_server_a_changed_server_and_a_removed_computer_are_refused() {
    let srv = sample("refuse");
    let other = sample("refuse-other");
    let l = net::listen(srv.clone(), "127.0.0.1:0").unwrap();
    let addr = l.address.to_string();
    let me = desktop("refuse-me");
    let wrong = devices::new_code(&other.config, "Desk", "test").unwrap();
    assert_eq!(net::enrol(&addr, &me, &wrong), Err(ConnectError::WrongServer), "a code made by another server");
    assert!(me.trusted(&addr).is_none(), "nothing trusted after a wrong code");
    assert!(net::enrol(&addr, &me, "ABCD-EFGH-JKLM").is_err());
    let r = join(&srv, &addr, &me, "Desk");
    sign_in(&r, "avery");
    // Removed on the server: cut off at the next request, and cannot connect again.
    devices::remove_named(&srv.config, "Desk").unwrap();
    assert!(err_has(r.call("list_clients", json!({ "text": "" })), "not enrolled"));
    assert!(matches!(Remote::connect(&addr, me.clone(), quiet()), Err(ConnectError::NotEnrolled)));
    // Another server at the trusted address: refused, both fingerprints named.
    drop(l);
    let end = Instant::now() + Duration::from_secs(5);
    let l2 = loop {
        match net::listen(other.clone(), &addr) {
            Ok(l2) => break l2,
            Err(e) if Instant::now() < end => {
                let _ = e;
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => panic!("the old server did not let go of the port: {e}"),
        }
    };
    match Remote::connect(&addr, me.clone(), quiet()) {
        Err(ConnectError::Changed { was, now }) => assert_ne!(was, now),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("connected to a server whose certificate changed"),
    }
    drop(l2);
}

#[test]
fn the_app_own_client_id_cannot_be_used_from_the_network() {
    let srv = sample("local");
    let l = net::listen(srv.clone(), "127.0.0.1:0").unwrap();
    let addr = l.address.to_string();
    let me = desktop("local-me");
    let code = devices::new_code(&srv.config, "Desk", "test").unwrap();
    net::enrol(&addr, &me, &code).unwrap();
    srv.call(psa_server::LOCAL_CLIENT, None, "sign_in", &json!({ "username": "avery", "password": PW })).unwrap();
    let r = Remote::connect_as(&addr, me.clone(), quiet(), Hello { client: psa_server::LOCAL_CLIENT.into(), protocol: net::PROTOCOL });
    assert!(r.is_err(), "the network cannot take over the app's own sign-in");
}

#[test]
fn stopping_sharing_closes_the_port() {
    let srv = sample("stop");
    let l = net::listen(srv.clone(), "127.0.0.1:0").unwrap();
    let addr = l.address;
    assert!(TcpStream::connect_timeout(&addr, Duration::from_secs(1)).is_ok());
    l.stop();
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(300)).is_err() {
            break;
        }
        assert!(Instant::now() < end, "the port is still open after stop");
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A TCP proxy that keeps every byte going each way.
fn recording_proxy(to: std::net::SocketAddr) -> (String, Arc<Mutex<Vec<u8>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let up = TcpStream::connect(to).unwrap();
            for (mut from, mut into) in [(c.try_clone().unwrap(), up.try_clone().unwrap()), (up, c)] {
                let seen = s2.clone();
                std::thread::spawn(move || {
                    let mut buf = [0u8; 8192];
                    while let Ok(n) = from.read(&mut buf) {
                        if n == 0 || into.write_all(&buf[..n]).is_err() {
                            break;
                        }
                        seen.lock().unwrap().extend_from_slice(&buf[..n]);
                    }
                    let _ = into.shutdown(std::net::Shutdown::Both);
                });
            }
        }
    });
    (addr, seen)
}

#[test]
fn everything_on_the_wire_is_encrypted() {
    let srv = sample("wire");
    let l = net::listen(srv.clone(), "127.0.0.1:0").unwrap();
    let (via, seen) = recording_proxy(l.address);
    let me = desktop("wire-me");
    let r = join(&srv, &via, &me, "Desk");
    sign_in(&r, "robin");
    r.call("add_client", json!({ "name": "Plaintext Probe Ltd", "phone": "" })).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let bytes = seen.lock().unwrap().clone();
    assert!(bytes.len() > 1000);
    assert_eq!(&bytes[..3], &[0x16, 0x03, 0x01], "a TLS handshake first");
    let text = String::from_utf8_lossy(&bytes);
    for plain in ["sign_in", "robin", PW, "Plaintext Probe", "add_client"] {
        assert!(!text.contains(plain), "{plain} seen in clear on the wire");
    }
}

/// The headless server: an enrolment code from the command line, then serving; answers lost on
/// the way back (every second change) are sent again and nothing is done twice.
#[test]
fn the_headless_server_serves_and_nothing_is_done_twice_when_answers_are_lost() {
    let data = dir("bin");
    let bin = env!("CARGO_BIN_EXE_psa-server");
    let out = std::process::Command::new(bin).args(["--data", data.to_str().unwrap(), "--enroll", "Desk"]).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let code = text.split("Code for Desk: ").nth(1).and_then(|t| t.split_whitespace().next()).unwrap_or_else(|| panic!("{text}")).to_string();
    let mut child = std::process::Command::new(bin)
        .args(["--data", data.to_str().unwrap(), "--listen", "127.0.0.1:0", "--sample"])
        .env("PSA_SAMPLE_PASSWORD", PW)
        .env("PSA_TEST_DROP_EVERY", "2")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = String::new();
    {
        use std::io::BufRead;
        let mut rd = std::io::BufReader::new(child.stdout.take().unwrap());
        while !first.contains(" on ") {
            first.clear();
            rd.read_line(&mut first).unwrap();
        }
        std::thread::spawn(move || for _ in rd.lines() {});
    }
    let addr = first.trim().rsplit(' ').next().unwrap().to_string();
    let result = std::panic::catch_unwind(|| {
        let me = desktop("bin-me");
        net::enrol(&addr, &me, &code).unwrap();
        let r = Remote::connect(&addr, me.clone(), quiet()).unwrap();
        sign_in(&r, "avery");
        for i in 0..6 {
            r.call("add_client", json!({ "name": format!("Once Only {i}"), "phone": "" })).unwrap();
        }
        let list = r.call("list_clients", json!({ "text": "Once Only" })).unwrap();
        assert_eq!(list.as_array().unwrap().len(), 6, "{list}");
        // The data file is on the server's folder.
        assert!(data.join("psa.db").is_file());
    });
    let _ = child.kill();
    let _ = child.wait();
    result.unwrap();
}
