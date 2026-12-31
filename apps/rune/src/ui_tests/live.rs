//! PSA Live (`cargo test --features live`): a new file holds no sample data, a file that cannot
//! be opened stops the app, and the folders the PSA Live before this one left are used as they are.
//!
//! Each test runs itself again in a process of its own whose HOME and XDG folders are temporary,
//! with PSA_DATA unset, so that the app chooses its own folders inside them as it does for a
//! person. Linux only: nothing here tries Windows.

use super::{Folder, Ui};
use crate::edition;
use psa_server::host::Host;
use rune::Key;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const PASSWORD: &str = "check-only-live-pw";
const SAMPLE_TABLES: [&str; 8] = ["clients", "contacts", "tickets", "invoices", "assets", "techs", "time_entries", "contracts"];

/// Runs `test` in a process whose home is a temporary folder, which it is given.
fn in_own_folders(name: &str, share: bool, test: fn(&Path)) {
    if let Some(root) = std::env::var_os("PSA_SAMPLE_TEST_ROOT") {
        return test(Path::new(&root));
    }
    let root = Folder::new();
    let at = |sub: &str| root.0.join(sub);
    let mut run = Command::new(std::env::current_exe().expect("this test program"));
    run.args([&format!("ui_tests::live::{name}"), "--exact", "--nocapture"])
        .env("PSA_SAMPLE_TEST_ROOT", &root.0)
        .env("HOME", &root.0)
        .env("XDG_DATA_HOME", at("d"))
        .env("XDG_CONFIG_HOME", at("f"))
        .env("XDG_CACHE_HOME", at("c"))
        .env("TZ", "America/New_York")
        // PSA Live must not make sample data even when the sample password is set.
        .env("PSA_SAMPLE_PASSWORD", PASSWORD);
    for k in ["PSA_DATA", "PSA_SAMPLE_DATA", "PSA_DOCUMENTS", "PSA_SERVER", "PSA_SHARE_ADDRESS"] {
        run.env_remove(k);
    }
    if share {
        let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a free port").port();
        run.env("PSA_SHARE_ADDRESS", format!("127.0.0.1:{port}"));
    }
    let out = run.output().expect("running the test again");
    let said = String::from_utf8_lossy(&out.stdout);
    println!("{said}{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("1 passed"), "{name} failed in its own process (above)");
}

fn data(root: &Path) -> PathBuf {
    root.join("d").join("PSA-Live")
}

fn config(root: &Path) -> PathBuf {
    root.join("f").join("tech.psa.live")
}

/// The app as it is started for a person, on the folders it chooses itself.
fn open(root: &Path) -> Ui {
    assert!(edition::test_dir().is_none() && edition::folders().data == data(root));
    let rt = crate::app().headless_runtime(super::SIZE, rune::Env::new(true, 1.0));
    // `Ui` reads the data file in its folder, and removes the folder when it is done.
    let mut ui = Ui { rt, folder: Folder(data(root)), failed: Vec::new() };
    ui.settle();
    ui
}

fn count(ui: &Ui, table: &str) -> i64 {
    ui.number(&format!("SELECT COUNT(*) FROM {table}"))
}

fn counts(ui: &Ui) -> BTreeMap<&'static str, i64> {
    SAMPLE_TABLES.iter().map(|t| (*t, count(ui, t))).collect()
}

/// Each file under `folder` and what is in it.
fn digest(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(base, &path, out);
            } else {
                let name = path.strip_prefix(base).expect("under the folder").to_string_lossy().into_owned();
                out.insert(name, std::fs::read(&path).expect("a file"));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(folder, folder, &mut out);
    out
}

fn listed(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn sign_in(ui: &mut Ui, who: &str) {
    ui.sign_in(who, PASSWORD);
}

#[test]
fn empty_start() {
    in_own_folders("empty_start", false, |root| {
        let (data, config) = (data(root), config(root));
        let mut ui = open(root);
        let title = ui.rt.window_title().map(str::to_string);
        ui.check("the window is called PSA Live", title.as_deref() == Some("PSA Live"), &title);
        let other = !root.join("d/PSA").exists() && !root.join("d/PSA-Sample").exists() && data.join("psa.db").exists();
        ui.check("the data file is in PSA-Live and there is no sample folder", other, listed(&root.join("d")));
        let keys: Vec<String> = digest(&config).into_keys().collect();
        ui.check("this computer's key is in tech.psa.live", config.join("device").is_dir(), &keys);
        let got = counts(&ui);
        ui.check("the new file holds no sample records", got.values().all(|n| *n == 0), &got);
        // Name, username, password, password again.
        ui.retype("name", "First Admin");
        ui.press(Key::Tab);
        ui.type_text("first");
        ui.press(Key::Tab);
        ui.type_text(PASSWORD);
        ui.press(Key::Tab);
        ui.type_text(&format!("{PASSWORD}x"));
        ui.press(Key::Enter);
        let techs = count(&ui, "techs");
        ui.check("two different passwords make nobody", techs == 0, techs);
        ui.press(Key::Backspace);
        ui.press(Key::Enter);
        assert_eq!(count(&ui, "techs"), 1, "the administrator: {:?}", ui.rt.state.error);
        ui.relaunch();
        sign_in(&mut ui, "first");
        let got = counts(&ui);
        let signed = ui.rt.state.me.is_some();
        let only = signed && got.iter().all(|(t, n)| *n == i64::from(*t == "techs"));
        ui.check("after a restart the administrator is there and nothing else", only, &got);
        let kept = !data.join("rune-ui.json").exists();
        ui.check("how the screens were left is kept out of the data folder", kept, kept);
        ui.finish();
    });
}

#[test]
fn not_opened() {
    in_own_folders("not_opened", false, |root| {
        let db = data(root).join("psa.db");
        std::fs::create_dir_all(data(root)).expect("the data folder");
        let junk = b"not a database ".repeat(1000);
        std::fs::write(&db, &junk).expect("the junk file");
        let mut ui = open(root);
        let picture = |ui: &Ui| ui.rt.elements().into_iter().filter(|e| !e.exiting).map(|e| format!("{:?} {:?} {:?}", e.key, e.text, e.rect)).collect::<Vec<_>>();
        let before = picture(&ui);
        let (x, y) = (super::SIZE.0 / 2.0, super::SIZE.1 / 2.0);
        ui.rt.pointer_move(x, y);
        ui.rt.pointer_down(x, y);
        ui.rt.pointer_up(x, y);
        ui.type_text("someone");
        ui.press(Key::Enter);
        let same = !before.is_empty() && picture(&ui) == before;
        ui.check("a data file that cannot be opened leaves nothing to fill in", same, picture(&ui));
        let left = std::fs::read(&db).is_ok_and(|b| b == junk);
        ui.check("and the file is left as it was", left, left);
        ui.finish();
    });
}

/// The folders as the PSA Live before this one left them: the data file, this computer's key and
/// the server folder, sharing left on for this computer only, and a chosen documents folder. The
/// two settings files are written here, as that app wrote them. Its server's status is returned.
fn old_folders(root: &Path, chosen: &Path) -> (String, Option<String>) {
    let (data, config) = (data(root), config(root));
    let host = Host::new(data, config.clone(), false, || {}).expect("a host");
    host.start();
    let call = |cmd: &str, args: Value| host.call(cmd, args).unwrap_or_else(|e| panic!("{cmd}: {e}"));
    call("setup_first_admin", json!({ "person": null, "name": "Old Admin", "username": "old", "password": PASSWORD }));
    let client = call("add_client", json!({ "name": "Kept Client", "phone": "555 0100" }));
    call("add_contact", json!({ "clientId": client, "name": "Kept Contact", "email": "kept@example.invalid", "phone": "" }));
    let status = host.sharing_set(true, true).expect("sharing");
    host.test_exit();
    std::fs::write(config.join("team.json"), r#"{"server":null,"sharing":true,"local_only":true}"#).expect("team.json");
    std::fs::write(config.join("desktop.json"), json!({ "documents": chosen }).to_string()).expect("desktop.json");
    (status.device_fingerprint, status.server_fingerprint)
}

fn listening(address: &SocketAddr) -> bool {
    TcpStream::connect_timeout(address, Duration::from_secs(1)).is_ok()
}

fn layout(db: &Path) -> i64 {
    let db = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("the data file");
    db.query_row("PRAGMA user_version", [], |r| r.get(0)).expect("its layout")
}

/// The files named with this ending anywhere under `folder`.
fn ending(folder: &Path, end: &str) -> Vec<String> {
    digest(folder).into_keys().filter(|n| n.ends_with(end)).collect()
}

#[test]
fn takes_over() {
    in_own_folders("takes_over", true, |root| {
        let share: SocketAddr = std::env::var("PSA_SHARE_ADDRESS").expect("an address").parse().expect("a local address");
        let (data, config) = (data(root), config(root));
        let db = data.join("psa.db");
        let chosen = root.join("Chosen documents");
        let (device, server) = old_folders(root, &chosen);
        let limit = Instant::now() + Duration::from_secs(10);
        while listening(&share) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(!listening(&share), "the old app is still sharing");
        let settings = digest(&config);
        let kept: Vec<&String> = settings.keys().filter(|n| matches!(n.split('/').next(), Some("device" | "server" | "team.json" | "desktop.json"))).collect();
        let was_layout = layout(&db);

        let mut ui = open(root);
        let made = counts(&ui);
        let resumed = listening(&share);
        ui.check("sharing that was left on resumes", resumed, share);
        sign_in(&mut ui, "old");
        ui.nav("Clients");
        ui.nav("Assets");
        ui.click("export-csv");
        let saved = ending(&chosen, ".csv");
        ui.check("a file is saved in the documents folder the old app was set to", !saved.is_empty(), (&saved, ending(root, ".csv")));
        if let Some(host) = ui.rt.state.backend.as_ref().and_then(|b| b.host()) {
            host.test_exit();
        }
        let now = digest(&config);
        let same = kept.iter().all(|n| now.get(*n) == settings.get(*n))
            && kept.iter().any(|n| n.starts_with("device/"))
            && kept.iter().any(|n| n.starts_with("server/"))
            && ["team.json", "desktop.json"].iter().all(|f| kept.iter().any(|n| *n == f));
        ui.check("the key, the server folder, sharing and the documents choice are unchanged", same, &kept);
        let added: Vec<&String> = now.keys().filter(|n| !settings.contains_key(*n)).collect();
        ui.check("nothing was added to the settings folder but what the screens keep", added.iter().all(|n| *n == "rune-ui.json"), &added);
        let records = counts(&ui);
        ui.check("the records are the same", records == made && made["clients"] == 1 && made["contacts"] == 1 && made["techs"] == 1, &made);
        let folders = listed(&root.join("d"));
        ui.check("no other data folder was made", folders == ["PSA-Live"], &folders);
        let is = layout(&db);
        ui.check("the data file's layout is one the old app can read", is == was_layout, (was_layout, is));

        // The old app's own parts (the server inside it and the files library) read them again.
        let host = Host::new(data.clone(), config.clone(), false, || {}).expect("a host");
        host.start();
        let me = host.call("sign_in", json!({ "username": "old", "password": PASSWORD }));
        let after = host.status();
        let docs = psa_files::documents::view(&config);
        let clients = host.call("list_clients", json!({ "text": "" })).unwrap_or_default();
        let names: Vec<&str> = clients.as_array().into_iter().flatten().filter_map(|c| c["name"].as_str()).collect();
        let reads = me.is_ok()
            && names.contains(&"Kept Client")
            && Path::new(&docs.path) == chosen
            && after.mode == "sharing"
            && after.device_fingerprint == device
            && after.server_fingerprint == server;
        ui.check("the old app still reads the folders afterwards", reads, (&names, &docs.path, &after.mode));
        host.test_exit();
        ui.finish();
    });
}
