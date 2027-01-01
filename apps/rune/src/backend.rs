//! Where the data is: the server inside this app, or a team server (`psa_server::host`).
//! Commands run on a worker thread, never on the window's thread; each command
//! carries what to do with its answer, which `poll` runs on the window's thread.

use crate::{Screen, State, data, edition, files};
use psa_server::host::Host;
use psa_server::{LOCAL_CLIENT, Server};
use rune::Waker;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, OnceLock};

type Then = Box<dyn FnOnce(&mut State, Value) -> Result<(), String> + Send>;
pub type Reply = (Result<Value, String>, Then);
/// A command, what to do with its answer, and which sign-in screen it was asked from (`forget`).
type Job = (&'static str, Value, Then, u64);

/// How this copy of the app was left (the schedule's layout). The worker answers these itself, from
/// a small file beside the data: they are not the server's business.
pub const UI_PREFS: &str = "ui_prefs";
pub const SAVE_UI_PREFS: &str = "save_ui_prefs";

pub struct Backend {
    jobs: Sender<Job>,
    replies: Receiver<(Reply, u64)>,
    epoch: u64,
    /// Commands sent whose answers have not been taken, so that a test knows when to look.
    #[cfg(test)]
    pub outstanding: usize,
    /// Someone else changed the data since the screens last read it.
    changed: Arc<AtomicBool>,
    /// Set once the worker has made it, for signing out as the app closes.
    host: Arc<OnceLock<Arc<Host>>>,
}

fn read_prefs(file: &std::path::Path) -> Value {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}))
}

fn open(dir: PathBuf) -> Arc<Server> {
    Server::open(&dir, dir.join("server"), true)
}

pub fn read<T: DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|e| format!("internal error: an answer could not be read ({e})"))
}

/// The team commands of this computer itself (`Host`), under their own names;
/// every other command is a screen request, for the server this computer or the team's.
fn run(host: &Host, cmd: &str, args: Value) -> Result<Value, String> {
    let text = |k: &str| args[k].as_str().unwrap_or_default().to_string();
    let answer = |v: psa_server::TeamStatus| serde_json::to_value(v).map_err(|e| e.to_string());
    match cmd {
        "team_status" => answer(host.status()),
        "team_connect" => host.team_connect(&text("address"), args["code"].as_str()),
        "team_trust" => host.team_trust(&text("address"), &text("fingerprint")),
        "team_leave" => answer(host.team_leave()),
        "sharing_set" => host.sharing_set(args["on"] == true, args["local_only"] == true).and_then(answer),
        _ => host.call(cmd, args),
    }
}

impl Backend {
    pub fn open(waker: Waker) -> Backend {
        let folders = edition::folders();
        // A test never opens anything but folders it made.
        #[cfg(test)]
        assert!(edition::may_open(&folders), "a test opened the app's data without a folder of its own (edition::use_test_dir)");
        #[cfg(test)]
        let scratch = edition::test_dir().is_some();
        let edition::Folders { data: dir, config } = folders;
        let (jobs, taken) = channel::<Job>();
        let (answer, replies) = channel();
        let changed = Arc::new(AtomicBool::new(false));
        let made = Arc::new(OnceLock::new());
        let (flag, keep) = (changed.clone(), made.clone());
        std::thread::spawn(move || {
            let prefs = config.join("rune-ui.json");
            let wake = waker.clone();
            // A test's documents go under its own folder, never into the real Documents.
            #[cfg(test)]
            if scratch {
                psa_files::documents::use_test_default(config.join("Documents"));
            }
            // A new, empty file gets the sample data, except in PSA Live.
            let host = Host::new(dir, config.clone(), !edition::LIVE, move || {
                flag.store(true, Ordering::SeqCst);
                wake();
            })
            .map(Arc::new);
            if let Ok(h) = &host {
                let _ = keep.set(h.clone());
                h.start();
            }
            for (cmd, args, then, epoch) in taken {
                let result = match cmd {
                    UI_PREFS => Ok(read_prefs(&prefs)),
                    SAVE_UI_PREFS => {
                        // Only what is named changes; the other choices stay.
                        let mut kept = read_prefs(&prefs);
                        if let (Some(kept), Value::Object(new)) = (kept.as_object_mut(), args) {
                            kept.extend(new);
                        }
                        std::fs::create_dir_all(&config).and_then(|()| std::fs::write(&prefs, kept.to_string())).map(|()| Value::Null).map_err(|e| format!("The choice could not be remembered ({e})."))
                    }
                    _ => host.as_ref().map_err(String::clone).and_then(|h| files::run(&config, cmd, args, |c, a| run(h, c, a.clone()))),
                };
                if answer.send(((result, then), epoch)).is_err() {
                    break;
                }
                waker();
            }
        });
        Backend {
            jobs,
            replies,
            epoch: 0,
            #[cfg(test)]
            outstanding: 0,
            changed,
            host: made,
        }
    }

    pub fn take(&mut self) -> Vec<Reply> {
        let now = self.epoch;
        let all: Vec<(Reply, u64)> = self.replies.try_iter().collect();
        #[cfg(test)]
        {
            self.outstanding -= all.len();
        }
        all.into_iter().filter(|(_, epoch)| *epoch == now).map(|(reply, _)| reply).collect()
    }

    /// Answers still on their way are for a sign-in or a data file that has been left: drop them.
    pub fn forget(&mut self) {
        self.epoch += 1;
    }

    /// Whether someone else has changed the data since this was last asked.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::SeqCst)
    }

    pub fn host(&self) -> Option<Arc<Host>> {
        self.host.get().cloned()
    }
}

impl State {
    /// Asks the server for something; `then` gets the answer. A refusal, or an answer that cannot
    /// be read, is shown in `error`. In a scene there is no worker, so nothing is asked.
    pub fn ask<T: DeserializeOwned + 'static>(&mut self, cmd: &'static str, args: Value, then: impl FnOnce(&mut State, T) + Send + 'static) {
        let then: Then = Box::new(move |s, v| {
            then(s, read(v)?);
            Ok(())
        });
        if let Some(b) = &mut self.backend {
            #[cfg(test)]
            {
                b.outstanding += 1;
            }
            let _ = b.jobs.send((cmd, args, then, b.epoch));
        }
    }
}

impl State {
    /// Sends a change, once at a time: `done` runs when it is accepted. A refusal is shown in
    /// `error` and leaves what was typed.
    pub fn change<T: DeserializeOwned + 'static>(&mut self, cmd: &'static str, args: Value, done: impl FnOnce(&mut State, T) + Send + 'static) {
        if self.saving {
            return;
        }
        self.saving = true;
        self.error = None;
        self.note = None;
        self.ask(cmd, args, move |s, answer: T| {
            s.saving = false;
            done(s, answer);
        });
    }
}

type Put<P> = Box<dyn FnOnce(&mut P, Value) -> Result<(), String> + Send>;

/// One question about the thing a page is showing, and where on the page its answer goes.
pub struct Part<P> {
    cmd: &'static str,
    args: Value,
    put: Put<P>,
}

pub fn part<P, T: DeserializeOwned>(cmd: &'static str, args: Value, put: impl FnOnce(&mut P, T) + Send + 'static) -> Part<P> {
    let put = move |p: &mut P, v: Value| {
        put(p, read(v)?);
        Ok(())
    };
    Part { cmd, args, put: Box::new(put) }
}

impl State {
    /// Asks for each part. `page` finds where the answers go, and gives nothing when another
    /// thing has been chosen meanwhile, so that a late answer is dropped.
    pub fn ask_parts<P: 'static>(&mut self, parts: Vec<Part<P>>, page: impl Fn(&mut State) -> Option<&mut P> + Clone + Send + 'static) {
        for Part { cmd, args, put } in parts {
            let page = page.clone();
            self.ask(cmd, args, move |s, answer: Value| {
                if let Some(Err(e)) = page(s).map(|p| put(p, answer)) {
                    s.error = Some(e);
                }
            });
        }
    }
}

pub fn apply(s: &mut State, (result, then): Reply) {
    if let Err(e) = result.and_then(|v| then(s, v)) {
        s.saving = false;
        if !crate::team::signed_out(s, &e) {
            s.error = Some(e);
        }
    }
}

/// A screen with data in it and no window, for pictures: a throwaway folder, one of the sample
/// people, and `fill` to ask for what the screen shows.
pub fn scene(s: &mut State, screen: Screen, fill: impl FnOnce(&mut State, &Ask) -> Result<(), String>) {
    scene_as(s, "robin", screen, fill);
}

/// `scene` signed in as another of the sample people.
pub fn scene_as(s: &mut State, username: &str, screen: Screen, fill: impl FnOnce(&mut State, &Ask) -> Result<(), String>) {
    // Pictures are drawn from sample data, which PSA Live never makes.
    if edition::LIVE {
        s.error = Some("PSA Live has no sample data to draw.".to_string());
        return;
    }
    let dir = std::env::temp_dir().join(format!("psa-scene-{}", std::process::id()));
    // SAFETY: a scene is set up before any other thread starts.
    unsafe { std::env::set_var("PSA_SAMPLE_PASSWORD", "scene-only-sample") };
    let ask = Ask(open(dir.clone()));
    let go = |s: &mut State| -> Result<(), String> {
        s.me = Some(ask.get::<data::Me>("sign_in", json!({ "username": username, "password": "scene-only-sample" }))?);
        s.screen = screen;
        fill(s, &ask)
    };
    if let Err(e) = go(s) {
        s.error = Some(e);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Asks the server and waits for the answer: for scenes only.
pub struct Ask(Arc<Server>);

impl Ask {
    pub fn get<T: DeserializeOwned>(&self, cmd: &str, args: Value) -> Result<T, String> {
        read(self.0.call(LOCAL_CLIENT, None, cmd, &args)?)
    }

    pub fn fill<P>(&self, page: &mut P, parts: Vec<Part<P>>) -> Result<(), String> {
        for Part { cmd, args, put } in parts {
            put(page, self.get(cmd, args)?)?;
        }
        Ok(())
    }
}
