//! The PSA team server (#28): one computer keeps the data file; the team's desktops connect to
//! it over an encrypted connection, enrolled computers only, and every request is checked here
//! against the signed-in person's roles. `psa-server --help` lists every option.

use std::path::PathBuf;

use psa_server::net::{self, Identity};
use psa_server::{devices, Server};

const HELP: &str = "\
psa-server: the PSA team server. This computer keeps the data file; the team's desktops
connect to it over an encrypted connection, enrolled computers only, and every request is
checked here against the signed-in person's roles.

Usage:
  psa-server --data DIR [options]          serve the data file in DIR (psa.db; made if missing)
  psa-server --data DIR <command>          do one thing on the server computer, then stop

Serving:
  --data DIR            the folder of the data file (needed every time)
  --config DIR          the server's settings: its certificate and the enrolled computers
                        (default: DIR/.psa-server)
  --listen ADDR         the address to listen on (default 0.0.0.0:47320: every network)
                        use 127.0.0.1:47320 for this computer only
  --port N              listen on every network on port N (the same as --listen 0.0.0.0:N)
  --sample              put the sample data in a new, empty data file

Computers (on the server computer; the server may be running meanwhile):
  --enroll NAME         a one-time code for a computer called NAME to join (24 hours)
  --list-computers      the enrolled computers and when each was last seen
  --remove-computer NAME
                        remove an enrolled computer: it cannot connect any more
  --fingerprint         print the fingerprint desktops check

  -h, --help            show this help
";

#[derive(PartialEq)]
enum Command {
    Serve,
    Enroll(String),
    List,
    Remove(String),
    Fingerprint,
}

fn main() {
    let mut data: Option<PathBuf> = None;
    let mut config: Option<PathBuf> = None;
    let mut listen = format!("0.0.0.0:{}", net::DEFAULT_PORT);
    let mut sample = false;
    let mut command = Command::Serve;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--data" => data = Some(args.next().map(PathBuf::from).unwrap_or_else(|| usage("--data needs a folder"))),
            "--config" => config = Some(args.next().map(PathBuf::from).unwrap_or_else(|| usage("--config needs a folder"))),
            "--listen" => listen = args.next().unwrap_or_else(|| usage("--listen needs an address, such as 0.0.0.0:47320")),
            "--port" => {
                let p = args.next().unwrap_or_else(|| usage("--port needs a number"));
                let n: u16 = p.parse().unwrap_or_else(|_| usage(&format!("--port needs a number from 1 to 65535, not {p}")));
                listen = format!("0.0.0.0:{n}");
            }
            "--sample" => sample = true,
            "--enroll" | "--enrol" => set(Command::Enroll(args.next().unwrap_or_else(|| usage("--enroll needs the computer's name"))), &mut command),
            "--list-computers" => set(Command::List, &mut command),
            "--remove-computer" => set(Command::Remove(args.next().unwrap_or_else(|| usage("--remove-computer needs an enrolled computer's name"))), &mut command),
            "--fingerprint" => set(Command::Fingerprint, &mut command),
            "-h" | "--help" => {
                print!("{HELP}");
                return;
            }
            other => usage(&format!("unknown option {other}")),
        }
    }
    let data = data.unwrap_or_else(|| usage("--data is needed: the folder of the data file"));
    let config = config.unwrap_or_else(|| data.join(".psa-server"));
    let id = Identity::server(&config).unwrap_or_else(|e| fail(&format!("cannot make or read the server certificate: {e}")));
    match command {
        Command::Serve => {}
        Command::Fingerprint => {
            println!("{}", id.fingerprint);
            return;
        }
        Command::List => {
            let list = devices::list(&config);
            if list.is_empty() {
                println!("No computer is enrolled with this team server yet. Make a code with --enroll NAME.");
            }
            for d in list {
                println!("{}  enrolled {}  last seen {}", d.name, d.enrolled_at, d.last_seen.unwrap_or_else(|| "not yet".into()));
            }
            return;
        }
        Command::Remove(name) => {
            match devices::remove_named(&config, &name) {
                Ok(d) => println!("{} is removed: it cannot connect any more (if it is connected now, it is cut off at its next request).", d.name),
                Err(e) => fail(&e),
            }
            return;
        }
        Command::Enroll(name) => match devices::new_code(&config, &name, "the server computer") {
            Ok(code) => {
                println!("Code for {}: {code}", name.trim());
                println!("It works once, for 24 hours. On that computer: sign-in screen > Join a team server.");
                println!("The code also lets that computer check it reached this server. Fingerprint: {}", id.fingerprint);
                return;
            }
            Err(e) => fail(&e),
        },
    }
    let srv = Server::open(&data, config.clone(), sample);
    // Never serve a stand-in for a file that did not open: nothing done in it would be kept (#130).
    if let Some(why) = srv.startup_note() {
        fail(why);
    }
    // Tests only, debug builds only: lose the answer to every n-th change, as if the network
    // dropped it.
    #[cfg(debug_assertions)]
    if let Some(n) = std::env::var("PSA_TEST_DROP_EVERY").ok().and_then(|n| n.parse().ok()) {
        srv.drop_every.store(n, std::sync::atomic::Ordering::Relaxed);
    }
    let listener = std::net::TcpListener::bind(&listen).unwrap_or_else(|e| fail(&format!("cannot listen on {listen}: {e}")));
    let tls = net::tls_config(&srv).unwrap_or_else(|e| fail(&format!("cannot set up TLS: {e}")));
    println!("psa-server: serving {} on {}", data.display(), listener.local_addr().unwrap());
    println!("fingerprint: {}", id.fingerprint);
    if devices::list(&config).is_empty() {
        println!("No computer is enrolled yet: make a code for each with psa-server --data {} --enroll NAME", data.display());
    }
    use std::io::Write;
    let _ = std::io::stdout().flush();
    net::serve(srv, listener, tls, Default::default());
}

/// One command per run: a second one is refused rather than one silently winning.
fn set(c: Command, command: &mut Command) {
    if *command != Command::Serve {
        usage("give one command at a time (--enroll, --list-computers, ...)");
    }
    *command = c;
}

fn fail(why: &str) -> ! {
    eprintln!("psa-server: {why}");
    std::process::exit(1)
}

fn usage(why: &str) -> ! {
    eprintln!("psa-server: {why}");
    eprintln!("Run psa-server --help for every option.");
    std::process::exit(2)
}
