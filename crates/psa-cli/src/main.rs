//! `psa` (#131): read the PSA from a command line, or give an agent the same reads over MCP.
//!
//! It is a computer enrolled with a PSA server like a desktop, with its own key, but enrolled as an
//! agent: the server binds it to a user of its own and lets it read only. No password is asked for
//! or kept; what is kept is this program's key and the address, in the user's settings folder.

mod mcp;
mod ops;
mod text;

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use ops::{Ask, Kind, R};
use psa_server::net::{self, ConnectError, Identity, Remote, DEFAULT_PORT};
use serde_json::{json, Map, Value};

/// This program's settings for one PSA.
struct Home {
    dir: PathBuf,
}

const NOT_CONNECTED: &str = "Not connected to a PSA yet. In the PSA: Settings, Team server, Agents: make a code. Then: psa connect ADDRESS CODE";

impl Home {
    /// `PSA_CLI_HOME`, else the settings folder; one folder per profile, each with its own key.
    fn new(profile: &str) -> R<Home> {
        if profile.is_empty() || !profile.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
            return Err("A profile's name is letters, digits, - and _.".into());
        }
        let base = match std::env::var("PSA_CLI_HOME") {
            Ok(p) if !p.trim().is_empty() => PathBuf::from(p),
            _ => dirs::config_dir().ok_or("There is no settings folder for this user. Set PSA_CLI_HOME.")?.join("psa-cli"),
        };
        Ok(Home { dir: base.join(profile) })
    }

    fn address(&self) -> Option<String> {
        let t = std::fs::read_to_string(self.dir.join("server.json")).ok()?;
        serde_json::from_str::<Value>(&t).ok()?["address"].as_str().map(String::from)
    }

    fn identity(&self) -> R<Arc<Identity>> {
        Identity::desktop(&self.dir).map(Arc::new).map_err(|e| format!("This program's key could not be made or read in {}: {e}", self.dir.display()))
    }

    fn connect(&self, address: &str, code: &str) -> R<String> {
        let address = address.trim();
        let address = if address.contains(':') { address.to_string() } else { format!("{address}:{DEFAULT_PORT}") };
        let me = self.identity()?;
        net::enrol(&address, &me, code).map_err(|e| e.to_string())?;
        std::fs::write(self.dir.join("server.json"), json!({ "address": address }).to_string()).map_err(|e| format!("The address could not be saved: {e}"))?;
        Ok(address)
    }
}

/// The PSA, reached the first time it is asked something, and again if the connection broke.
struct Psa {
    home: Home,
    link: Mutex<Option<Remote>>,
}

impl Ask for Psa {
    fn ask(&self, cmd: &str, args: Value) -> R<Value> {
        let mut link = self.link.lock().unwrap_or_else(|p| p.into_inner());
        if link.is_none() {
            let address = self.home.address().ok_or(NOT_CONNECTED)?;
            let r = Remote::connect(&address, self.home.identity()?, Arc::new(|_| {})).map_err(|e| match e {
                ConnectError::NotEnrolled => "This agent has been removed from the PSA. Make a new code there (Settings, Team server, Agents) and connect again.".to_string(),
                ConnectError::Failed(why) => format!("{why} Is the PSA open and shared (Settings, Team server)?"),
                e => e.to_string(),
            })?;
            *link = Some(r);
        }
        link.as_ref().unwrap().call(cmd, args)
    }
}

fn status(a: &Psa) -> R<Value> {
    let s = a.ask("auth_state", Value::Null)?;
    let me = &s["me"];
    if me["user"].is_null() {
        return Err("The PSA answers, but this program is enrolled there as a computer, not an agent. Make a code under Agents, and connect again with another --profile.".into());
    }
    Ok(json!({ "connected_to": a.home.address(), "agent": me["user"]["name"], "user": me["user"]["username"], "role": me["role_names"], "access": "read only" }))
}

fn help() -> String {
    let mut t = String::from(
        "psa: read the PSA from the command line. It reads only; nothing can be changed.\n\n\
         Setting up\n\
         \x20 psa connect ADDRESS CODE   use the code made in the PSA: Settings, Team server, Agents\n\
         \x20 psa status                 which PSA this is connected to, and as whom\n\
         \x20 psa mcp                    serve these reads to an agent over MCP (stdin and stdout)\n\nReading\n",
    );
    for o in ops::OPS {
        let args: Vec<String> = o.params.iter().filter(|q| q.required).map(|q| q.name.to_uppercase()).collect();
        t.push_str(&format!("  {:<26} {}\n", format!("psa {} {}", o.name, args.join(" ")).trim_end(), o.help.split_inclusive(". ").next().unwrap_or("").trim()));
    }
    t.push_str(
        "\nOptions\n\
         \x20 --json            the answer as JSON\n\
         \x20 --profile NAME    another PSA, with its own connection (default: main)\n\
         \x20 psa READ --help   what a read takes\n",
    );
    t
}

fn op_help(o: &ops::Op) -> String {
    let mut t = format!("psa {}: {}\n", o.name, o.help);
    for q in o.params {
        let value = match q.kind {
            Kind::Flag => String::new(),
            Kind::Json => " JSON".into(),
            _ if !q.one_of.is_empty() => format!(" {}", q.one_of.join("|")),
            _ => " ...".into(),
        };
        t.push_str(&format!("  --{}{value}\n      {}{}\n", q.name, q.help, if q.required { " Needed; may be given without its name." } else { "" }));
    }
    t
}

/// `psa ticket 1042`, `psa tickets --client Acme --unassigned`: values without a name go to the
/// read's parameters in order (flags apart); several words left over belong to the last of them.
fn parse(o: &ops::Op, words: &[String]) -> R<Map<String, Value>> {
    let mut out = Map::new();
    let mut loose: Vec<&str> = vec![];
    let mut it = words.iter();
    while let Some(w) = it.next() {
        let Some(name) = w.strip_prefix("--") else {
            loose.push(w);
            continue;
        };
        let (name, joined) = match name.split_once('=') {
            Some((n, v)) => (n, Some(v.to_string())),
            None => (name, None),
        };
        let q = o.params.iter().find(|q| q.name == name).ok_or_else(|| format!("psa {} has no --{name}.\n\n{}", o.name, op_help(o)))?;
        if q.kind == Kind::Flag {
            out.insert(name.into(), Value::Bool(joined.is_none_or(|v| v != "false")));
        } else {
            let v = joined.or_else(|| it.next().cloned()).ok_or_else(|| format!("--{name} needs a value."))?;
            out.insert(name.into(), Value::String(v));
        }
    }
    let mut free = o.params.iter().filter(|q| q.kind != Kind::Flag && !out.contains_key(q.name)).map(|q| q.name).collect::<Vec<_>>().into_iter();
    // One thing wanted: all the words are it (psa client Birch Law).
    let needed = o.params.iter().filter(|q| q.required).count();
    if !loose.is_empty() && needed <= 1 && o.name != "read" {
        let k = free.next().ok_or_else(|| format!("psa {} takes no more words.\n\n{}", o.name, op_help(o)))?;
        out.insert(k.into(), Value::String(loose.join(" ")));
    } else {
        for w in loose {
            let k = free.next().ok_or_else(|| format!("psa {}: what is {w}?\n\n{}", o.name, op_help(o)))?;
            out.insert(k.into(), Value::String(w.into()));
        }
    }
    Ok(out)
}

/// The program's own options, wherever they stand, taken out of the words.
fn own_options(mut words: Vec<String>) -> R<(Vec<String>, bool, String)> {
    let json = words.iter().any(|w| w == "--json");
    words.retain(|w| w != "--json");
    let mut profile = std::env::var("PSA_CLI_PROFILE").ok().filter(|p| !p.is_empty()).unwrap_or_else(|| "main".into());
    if let Some(i) = words.iter().position(|w| w == "--profile") {
        words.remove(i);
        if i >= words.len() {
            return Err("--profile needs a name.".into());
        }
        profile = words.remove(i);
    }
    Ok((words, json, profile))
}

fn go() -> R<()> {
    let (words, as_json, profile) = own_options(std::env::args().skip(1).collect())?;
    let first = words.first().map(String::as_str).unwrap_or("help");
    let rest = words.get(1..).unwrap_or(&[]);
    // A reader that has seen enough (`psa clients | head`) closes the pipe: that is no error.
    let print = |t: &str| {
        let _ = std::io::stdout().write_all(t.as_bytes());
    };
    let show = |v: &Value| print(&if as_json { format!("{v:#}\n") } else { text::render(v) });
    if matches!(first, "help" | "--help" | "-h") {
        print(&match rest.first().and_then(|n| ops::op(n)) {
            Some(o) => op_help(o),
            None => help(),
        });
        return Ok(());
    }
    if matches!(first, "--version" | "-V") {
        print(&format!("psa {}\n", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    let psa = Psa { home: Home::new(&profile)?, link: Mutex::new(None) };
    match first {
        "connect" => {
            let [address, code] = rest else { return Err("Use: psa connect ADDRESS CODE, such as psa connect 127.0.0.1:47320 ABCD-EFGH-JKLM".into()) };
            psa.home.connect(address, code)?;
            show(&status(&psa)?);
        }
        "status" => show(&status(&psa)?),
        "mcp" => mcp::serve(&psa, std::io::stdin().lock(), std::io::stdout().lock()).map_err(|e| e.to_string())?,
        name => {
            let o = ops::op(name).ok_or_else(|| format!("There is no psa {name}. psa help lists what there is."))?;
            if rest.iter().any(|w| w == "--help" || w == "-h") {
                print(&op_help(o));
                return Ok(());
            }
            show(&ops::run(&psa, name, parse(o, rest)?)?);
        }
    }
    Ok(())
}

fn main() {
    if let Err(e) = go() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn got(name: &str, line: &str) -> R<Value> {
        parse(ops::op(name).unwrap(), &line.split_whitespace().map(String::from).collect::<Vec<_>>()).map(Value::Object)
    }

    #[test]
    fn words_go_where_a_person_means_them() {
        assert_eq!(got("client", "Birch Law").unwrap(), json!({ "client": "Birch Law" }));
        assert_eq!(got("tickets", "--which=breached --unassigned Acme Dental").unwrap(), json!({ "which": "breached", "unassigned": true, "client": "Acme Dental" }));
        assert_eq!(got("report", "sla 2026-12-01 2026-12-31").unwrap(), json!({ "kind": "sla", "from": "2026-12-01", "to": "2026-12-31" }));
        assert!(got("tickets", "--late").unwrap_err().contains("no --late"));
        assert!(got("owed", "Acme").is_err() && got("tickets", "--client").is_err());
    }
}
