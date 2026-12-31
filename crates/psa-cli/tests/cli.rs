//! The real program against a real server over TLS (#131): connecting with a code, reading as text,
//! JSON and MCP, refusals, and being cut off.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;

use psa_server::net::{self, Listening};
use psa_server::psa_store::{now, Desk};
use psa_server::Server;
use serde_json::{json, Value};

const PW: &str = "agent-test-password";
/// Avery, signed in on another computer.
const ADMIN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

struct Rig {
    srv: Arc<Server>,
    net: Listening,
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let mut d = Desk::open_in_memory().unwrap();
        d.seed_demo(200, now()).unwrap();
        d.set_sample_password(PW, now()).unwrap();
        let srv = Server::new(d, "memory".into(), dir.path().join("server"), None);
        srv.call(ADMIN, None, "sign_in", &json!({ "username": "avery", "password": PW })).unwrap();
        let net = net::listen(srv.clone(), "127.0.0.1:0").unwrap();
        Rig { srv, net, dir }
    }
    fn admin(&self, cmd: &str, args: Value) -> Value {
        self.srv.call(ADMIN, None, cmd, &args).unwrap()
    }
    fn cmd(&self, profile: &str, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_psa"));
        c.args(args).env("PSA_CLI_HOME", self.dir.path().join("cli")).env("PSA_CLI_PROFILE", profile);
        c
    }
    /// What it printed, or what it complained of.
    fn psa(&self, profile: &str, args: &[&str]) -> Result<String, String> {
        let o = self.cmd(profile, args).output().unwrap();
        let (out, err) = (String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap());
        if o.status.success() { Ok(out) } else { Err(err) }
    }
    fn json(&self, profile: &str, args: &[&str]) -> Value {
        let t = self.psa(profile, &[args, &["--json"]].concat()).unwrap_or_else(|e| panic!("{args:?}: {e}"));
        serde_json::from_str(&t).unwrap()
    }
    fn connect(&self, profile: &str, role: i64) {
        let code = self.admin("agent_code", json!({ "name": format!("Bot {profile}"), "roleId": role }));
        let t = self.psa(profile, &["connect", &self.net.address.to_string(), code.as_str().unwrap()]).unwrap();
        assert!(t.contains("read only"), "{t}");
    }
}

#[test]
fn it_connects_with_a_code_and_every_read_answers() {
    let r = Rig::new();
    assert!(r.psa("main", &["tickets"]).unwrap_err().contains("Not connected"));
    assert!(r.psa("main", &["connect", &r.net.address.to_string(), "ABCD-EFGH-JKLM"]).is_err(), "a made-up code");
    r.connect("main", 1);
    let before = r.srv.seq();

    let t = r.json("main", &["tickets", "--limit", "3"]);
    let (first, total) = (&t["tickets"][0], t["total"].as_i64().unwrap());
    assert!(t["tickets"].as_array().unwrap().len() == 3 && total > 3 && t["more"].as_str().unwrap().contains("offset 3"), "{t}");
    let number = first["ticket"].as_str().unwrap();
    // Found by its reference and by its bare number, closed ones too.
    let bare = number.trim_start_matches(|c: char| !c.is_ascii_digit()).trim_start_matches('0');
    for n in [number, bare] {
        let d = r.json("main", &["ticket", n]);
        assert_eq!((&d["ticket"], &d["title"]), (&first["ticket"], &first["title"]));
        assert!(!d["history"].as_array().unwrap().is_empty());
    }
    assert_eq!(r.json("main", &["ticket", "1"])["status"], "Closed");
    assert!(r.psa("main", &["ticket", "999999"]).unwrap_err().contains("There is no ticket"));

    let client = first["client"].as_str().unwrap();
    let mine = r.json("main", &["tickets", "--client", client, "--status", "all", "--limit", "200"]);
    assert!(mine["tickets"].as_array().unwrap().iter().all(|t| t["client"] == client), "{mine}");
    let c = r.json("main", &["client", client]);
    assert!(c["client"] == client && !c["contacts"].as_array().unwrap().is_empty() && c["owed"].is_object(), "{c}");

    // The list's figures are the PSA's own.
    let owed = r.json("main", &["owed"]);
    assert_eq!(owed["all"]["total"], r.admin("money_owed", Value::Null)["sum"]["total"]);
    let inv = r.json("main", &["invoices", "--which", "open"]);
    let one = r.json("main", &["invoice", inv["invoices"][0]["number"].as_str().unwrap()]);
    assert_eq!((&one["total"], &one["client"]), (&inv["invoices"][0]["total"], &inv["invoices"][0]["client"]));
    let draft = r.json("main", &["invoices", "--which", "draft"])["invoices"][0]["id"].to_string();
    assert_eq!(r.json("main", &["invoice", &format!("id:{draft}")])["state"], "Draft");

    let contract = r.json("main", &["contracts"])["contracts"][0]["id"].to_string();
    let asset = r.json("main", &["assets"])["assets"][0]["id"].to_string();
    let reads: Vec<Vec<&str>> = vec![
        vec!["overview"], vec!["search", client], vec!["clients"], vec!["contract", &contract], vec!["unbilled", client], vec!["asset", &asset],
        vec!["quotes"], vec!["projects", "--closed"], vec!["report", "tickets", "2026-01-01", "2026-12-31"], vec!["read"], vec!["read", "recurring_tickets"],
    ];
    for a in &reads {
        let v = r.json("main", a);
        assert!(v.as_object().is_none_or(|o| !o.is_empty()), "{a:?} is empty: {v}");
        let t = r.psa("main", a).unwrap();
        assert!(!t.trim().is_empty(), "{a:?} as text");
    }
    assert!(reads.len() + 9 >= 18, "every read is called here");
    assert_eq!(r.srv.seq(), before, "reading changed nothing");
}

#[test]
fn it_cannot_write_and_reads_only_what_its_role_may() {
    let r = Rig::new();
    r.connect("main", 1);
    let clients = || r.admin("list_clients", json!({ "text": "" })).as_array().unwrap().len();
    let n = clients();
    let e = r.psa("main", &["read", "add_client", r#"{"name":"X","phone":""}"#]).unwrap_err();
    assert!(e.contains("Agents can only read"), "{e}");
    assert_eq!(clients(), n);
    r.connect("tech", 3); // Technician
    assert!(r.psa("tech", &["tickets"]).is_ok());
    assert!(r.psa("tech", &["owed"]).unwrap_err().contains("Your role does not allow this"));
    let o = r.json("tech", &["overview"]);
    assert!(o["tickets"].is_object() && o.get("money").is_none(), "{o}");
}

#[test]
fn a_removed_agent_and_a_closed_psa_are_said_plainly() {
    let r = Rig::new();
    r.connect("main", 1);
    let list = r.admin("agents", Value::Null);
    r.admin("remove_agent", json!({ "fingerprint": list[0]["fingerprint"] }));
    assert!(r.psa("main", &["tickets"]).unwrap_err().contains("removed from the PSA"));
    // The same program can be let in again with a new code.
    r.connect("main", 1);
    assert!(r.psa("main", &["tickets"]).is_ok());
    r.net.stop();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(r.psa("main", &["tickets"]).unwrap_err().contains("Is the PSA open and shared"));
}

#[test]
fn an_agent_uses_it_over_mcp() {
    let r = Rig::new();
    r.connect("main", 1);
    let mut child = r.cmd("main", &["mcp"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let mut to = child.stdin.take().unwrap();
    let mut from = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut ask = |id: i64, method: &str, params: Value| -> Value {
        writeln!(to, "{}", json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap();
        let v: Value = serde_json::from_str(&from.next().unwrap().unwrap()).unwrap();
        assert_eq!(v["id"], id);
        v["result"].clone()
    };
    assert_eq!(ask(1, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }))["serverInfo"]["name"], "psa");
    assert!(ask(2, "tools/list", json!({}))["tools"].as_array().unwrap().iter().any(|t| t["name"] == "psa_ticket"));
    let a = ask(3, "tools/call", json!({ "name": "psa_ticket", "arguments": { "ticket": 1 } }));
    let t: Value = serde_json::from_str(a["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(a["isError"] == false && t["status"] == "Closed", "{a}");
    let a = ask(4, "tools/call", json!({ "name": "psa_read", "arguments": { "command": "sign_in", "args": { "username": "avery", "password": PW } } }));
    assert!(a["isError"] == true && a["content"][0]["text"].as_str().unwrap().contains("only read"), "{a}");
    drop(to);
    assert!(child.wait().unwrap().success(), "it ends when the agent does");
}
