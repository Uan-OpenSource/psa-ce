//! Settings, Team server: joining one, working on it, losing it, and sharing this computer's
//! file. The team server is `psa_server`'s own, in this process, on this computer only.

use super::kit::{sample_folder, seed};
use super::{Folder, PASSWORD, Ui};
use psa_server::host::test_share;
use psa_server::net::{self, Identity, Listening, Remote};
use psa_server::{Server, devices};
use serde_json::{Value, json};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).expect("a free port").port()
}

fn listening(port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1)).is_ok()
}

/// Draws until `done`, or ten seconds have gone; what `done` says at the end.
fn until(ui: &mut Ui, done: impl Fn(&Ui) -> bool) -> bool {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        ui.settle();
        if done(ui) || Instant::now() > limit {
            return done(ui);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// team.json, or nothing.
fn mode_file(ui: &Ui) -> Value {
    std::fs::read(ui.home().join("team.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({}))
}

fn theme_of(folder: &Path) -> Vec<String> {
    let db = rusqlite::Connection::open_with_flags(folder.join("psa.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("the data file");
    let mut statement = db.prepare("SELECT p.theme FROM tech_prefs p JOIN techs t ON t.id = p.tech_id WHERE t.username = 'robin'").expect("the query");
    statement.query_map([], |r| r.get(0)).and_then(Iterator::collect).expect("the themes")
}

/// devices.json: the computers that joined and the codes waiting.
fn register(config: &Path) -> Value {
    std::fs::read(config.join("devices.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| json!({ "devices": [], "codes": [] }))
}

fn count(config: &Path, what: &str) -> usize {
    register(config)[what].as_array().map_or(0, Vec::len)
}

/// Another computer on the team, speaking the server's own protocol.
fn desk(folder: &Folder, config: &Path, port: u16) -> Remote {
    let me = Identity::desktop(&folder.0).expect("its key");
    let address = format!("127.0.0.1:{port}");
    let code = devices::new_code(config, "Other desk", "the server computer").expect("a code");
    net::enrol(&address, &me, &code).expect("joining");
    Remote::connect(&address, Arc::new(me), Arc::new(|_| {})).expect("connecting")
}

struct TeamServer {
    data: Folder,
    port: u16,
    running: Option<(Arc<Server>, Listening)>,
}

impl TeamServer {
    fn new() -> TeamServer {
        let data = Folder::new();
        seed(&data.0);
        let mut server = TeamServer { data, port: free_port(), running: None };
        server.serve();
        server
    }

    fn config(&self) -> PathBuf {
        self.data.0.join(".psa-server")
    }

    /// Starts it: a server started again has forgotten every sign-in.
    fn serve(&mut self) {
        let srv = Server::open(&self.data.0, self.config(), false);
        let address = format!("127.0.0.1:{}", self.port);
        let limit = Instant::now() + Duration::from_secs(10);
        let listening = loop {
            match net::listen(srv.clone(), &address) {
                Ok(l) => break l,
                Err(e) => assert!(Instant::now() < limit, "cannot listen on {address}: {e}"),
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        self.running = Some((srv, listening));
    }

    fn stop(&mut self) {
        if let Some((_, l)) = self.running.take() {
            l.stop();
        }
        let limit = Instant::now() + Duration::from_secs(10);
        while listening(self.port) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(50));
        }
        // Connections already open see the stop at their next tick.
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn sign_in_at_card(ui: &mut Ui, who: &str) {
    ui.sign_in(who, PASSWORD);
}

fn signed_in_now(ui: &Ui) -> bool {
    ui.rt.state.me.is_some() && ui.has("nav-Dashboard")
}

#[test]
fn joining_a_team_server() {
    let mut server = TeamServer::new();
    let config = server.config();
    let address = format!("127.0.0.1:{}", server.port);
    let mut ui = Ui::open(sample_folder());
    let known = ui.home().join("device").join("known-servers.json");

    // Joining.
    ui.click("join-open");
    ui.retype("join-address", &address);
    ui.press(rune::Key::Enter);
    let file = mode_file(&ui);
    let asked = !known.exists() && file.get("server").is_none() && ui.has("trust");
    ui.check("a server new to this computer is not trusted or joined unasked", asked, &file);
    let code = devices::new_code(&config, "Front desk", "the server computer").expect("a code");
    ui.retype("join-code", &code.to_lowercase());
    ui.press(rune::Key::Enter);
    let file = mode_file(&ui);
    ui.check("a code joins the server and is remembered", file["server"] == address.as_str(), &file);
    let computers: Vec<String> = register(&config)["devices"].as_array().into_iter().flatten().filter_map(|d| d["name"].as_str().map(str::to_string)).collect();
    ui.check("the server lists this computer", computers.iter().any(|n| n == "Front desk"), &computers);

    // Working on it.
    let mine = theme_of(&ui.home());
    sign_in_at_card(&mut ui, "robin");
    let opened = signed_in_now(&ui);
    ui.check("signing in on the team server opens the app", opened, opened);
    ui.click("theme");
    let (theirs, local) = (theme_of(&server.data.0), theme_of(&ui.home()));
    ui.check("a change is stored on the server, not in this computer's file", theirs == ["uan-light"] && local == mine, (&theirs, &local));
    ui.nav("Queue");
    let picture = |ui: &Ui| ui.rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text).collect::<Vec<String>>();
    let before = picture(&ui);
    let other_key = Folder::new();
    let other = desk(&other_key, &config, server.port);
    other.call("sign_in", json!({ "username": "avery", "password": PASSWORD })).expect("signing in");
    let query = json!({ "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null });
    let listed = other.call("list_tickets", json!({ "query": query, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 8 })).expect("the tickets");
    let boot = other.call("boot", json!({})).expect("the lists");
    let priorities: Vec<i64> = boot["priorities"].as_array().expect("priorities").iter().filter_map(|p| p["id"].as_i64()).collect();
    for row in listed["rows"].as_array().expect("rows") {
        let last = *priorities.last().expect("a priority");
        let to = if row["priority"]["id"].as_i64() != Some(last) { last } else { priorities[0] };
        other.call("set_priority", json!({ "ticketId": row["id"], "priorityId": to })).expect("a change");
    }
    let changed = until(&mut ui, |ui| picture(ui) != before);
    ui.check("a change made on another computer shows in the open queue", changed, changed);

    // A server started again has forgotten the sign-in.
    server.stop();
    server.serve();
    ui.nav("Dashboard");
    let out = until(&mut ui, |ui| !signed_in_now(ui));
    ui.check("when the server no longer knows the sign-in, the sign-in screen comes back", out, out);
    sign_in_at_card(&mut ui, "robin");
    let back = signed_in_now(&ui);
    ui.check("and signing in again works", back, back);

    // Unreachable.
    server.stop();
    ui.relaunch();
    let found = ui.filled(360.0);
    let file = mode_file(&ui);
    let said = found.len() == 1 && ui.has("unreached") && !signed_in_now(&ui) && file["server"] == address.as_str();
    ui.check("a server that cannot be reached is said, with nothing opened instead", said, &found);
    server.serve();
    ui.click("retry");
    sign_in_at_card(&mut ui, "robin");
    let reached = signed_in_now(&ui);
    ui.check("Try again reaches the server once it is back", reached, reached);
    devices::remove_named(&config, "Front desk").expect("removing it");
    ui.relaunch();
    let found = ui.filled(360.0);
    let shut = found.len() == 1 && !signed_in_now(&ui);
    ui.check("a removed computer is not let in", shut, &found);
    ui.click("leave"); // Work on this computer only, beside Try again
    let file = mode_file(&ui);
    ui.check("Work on this computer only goes back to this computer's file", file["server"].is_null(), &file);
    sign_in_at_card(&mut ui, "robin");
    ui.click("theme");
    let now = theme_of(&ui.home());
    ui.check("and changes are stored there again", now != mine, &now);
    ui.finish();
    server.stop();
}

#[test]
fn sharing_this_computers_file() {
    let share = free_port();
    let folder = sample_folder();
    test_share::set(&folder.0, &format!("127.0.0.1:{share}"));
    let mut ui = Ui::open(folder);
    let mine_config = ui.home().join("server");

    sign_in_at_card(&mut ui, "jamie");
    ui.settings("team server");
    let found = ui.filled(350.0);
    let none = found.is_empty() && ui.has("team-server") && !listening(share);
    ui.check("a manager, who does not manage users, is offered no sharing", none, &found);
    ui.relaunch();
    sign_in_at_card(&mut ui, "avery");
    ui.settings("team server");
    let quiet = !listening(share);
    ui.check("working alone opens no port", quiet, quiet);
    let first = ui.filled(350.0)[0].clone();
    ui.click(&first);
    let file = mode_file(&ui);
    let open = first == "share" && listening(share) && file["sharing"] == true && file["local_only"] == false;
    ui.check("Share this PSA with my team opens the port", open, &file);
    let made = ui.filled(350.0);
    ui.check("sharing offers codes for computers and agents", made.len() == 2, &made);
    ui.retype("computer-name", "laptop");
    ui.click("computer-code");
    let names: Vec<String> = register(&mine_config)["codes"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str().map(str::to_string)).collect();
    ui.check("Make a code makes one for the computer named", names == ["laptop"], &names);
    ui.retype("agent-name", "claude");
    ui.choose("agent-role", 1); // the second role offered
    ui.click("agent-code");
    let codes = register(&mine_config)["codes"].clone();
    let agent = codes.as_array().is_some_and(|c| c.iter().any(|c| c.get("agent").is_some_and(|a| !a.is_null()) && c["name"] == "claude"));
    ui.check("Make an agent code makes one that works as a user of its own", agent, &codes);
    let other_key = Folder::new();
    let other = desk(&other_key, &mine_config, share);
    let refused = other.call("list_tickets", json!({})).err().unwrap_or_default();
    ui.check("a computer that joined reads nothing before signing in", refused.contains("Sign in first"), &refused);
    drop(other);
    // The page reads the list again while a code waits.
    until(&mut ui, |ui| ui.has("remove-computer-Other desk"));
    let had = count(&mine_config, "devices");
    ui.click("remove-computer-Other desk");
    let left = register(&mine_config)["devices"].clone();
    ui.check("Remove takes a computer off the list", had == 1 && left == json!([]), (had, &left));
    ui.relaunch();
    let again = listening(share);
    ui.check("sharing left on starts again with the app", again, again);
    sign_in_at_card(&mut ui, "avery");
    ui.settings("team server");
    ui.click("stop-sharing");
    let closed = until(&mut ui, |_| !listening(share));
    let file = mode_file(&ui);
    ui.check("Stop sharing closes the port", closed && file["sharing"] == false, &file);
    ui.click("share-local");
    let file = mode_file(&ui);
    let local = listening(share) && file["local_only"] == true;
    ui.check("Let agents on this computer read it opens to this computer only", local, &file);
    ui.click("stop-sharing");
    ui.finish();
}
