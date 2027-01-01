//! The app driven in the test's own process, with no window or display: `cargo test`.
//!
//! Each test makes its own `Ui`, which has its own data folder (sample data) and runs the app as
//! `main` builds it. Elements are found by key, label or text, never by where they are.

mod accounting;
mod asset_import;
mod assets;
mod clients;
mod contracts;
mod dashboard;
mod drive;
mod client_page;
mod email;
mod files;
mod integrations;
mod invoices;
mod lists;
pub mod kit;
mod leave;
mod owed;
mod permissions;
mod projects;
mod quotes;
mod refresh;
mod reports;
mod schedule;
mod settings;
mod settings_more;
mod shared;
mod signin;
mod team;
mod ticket_gaps;
mod ticket_page;
mod tickets;
mod topbar;
mod timesheets;
mod unsorted;
#[cfg(all(feature = "live", not(windows)))]
mod live;

use crate::{State, edition};
use psa_server::psa_store::{Desk, now};
use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// Only ever for the throwaway sample people.
const PASSWORD: &str = "check-only-sample-pw";
const SIZE: (f32, f32) = (1440.0, 900.0);
const DT: f64 = 1.0 / 60.0;

pub struct Ui {
    // Dropped before the folder under it is removed.
    rt: Runtime<State>,
    folder: Folder,
    failed: Vec<String>,
}

/// A temporary data folder, removed when the test is done with it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Folder {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("psa-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        Folder(dir)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Ui {
    /// New sample data, and the app signed in as one of its people.
    pub fn start(who: &str) -> Ui {
        // The app would join the team server this names instead of using the test's folder.
        assert!(std::env::var_os("PSA_SERVER").is_none(), "unset PSA_SERVER before running the tests");
        let folder = Folder::new();
        let mut desk = Desk::open_dir(&folder.0).expect("a new data file");
        desk.seed_demo(5000, now()).expect("sample data");
        desk.set_sample_password(PASSWORD, now()).expect("sample password");
        drop(desk);
        edition::use_test_dir(folder.0.clone());
        let rt = crate::app().headless_runtime(SIZE, Env::new(true, 1.0));
        let mut ui = Ui { rt, folder, failed: Vec::new() };
        ui.settle();
        ui.retype("username", who);
        ui.retype("password", PASSWORD);
        ui.press(Key::Enter);
        assert!(ui.rt.state.me.is_some(), "{who} could not sign in: {:?}", ui.rt.state.error);
        ui
    }

    /// Draws until every command sent has been answered and the answer drawn.
    fn settle(&mut self) {
        let limit = Instant::now() + Duration::from_secs(60);
        let mut quiet = 0;
        while quiet < 3 {
            self.rt.frame(DT);
            let waiting = self.rt.state.backend.as_ref().is_some_and(|b| b.outstanding > 0);
            if waiting {
                quiet = 0;
                assert!(Instant::now() < limit, "the server did not answer in 60 s");
                std::thread::sleep(Duration::from_millis(2));
            } else {
                quiet += 1;
            }
        }
    }

    /// What is on the screen and can be seen or scrolled to.
    fn elements(&self) -> Vec<ElementInfo> {
        self.rt.elements().into_iter().filter(|e| !e.exiting).collect()
    }

    /// The keys of the boxes that can be typed in.
    pub fn boxes(&self) -> Vec<String> {
        self.elements().into_iter().filter(|e| e.role == "textbox" && !e.disabled).filter_map(|e| e.key).collect()
    }

    /// `click`, for a walk over everything: false when it cannot be reached, as in a folded section.
    pub fn try_click(&mut self, key: &str) -> bool {
        if self.rt.try_click(key).is_err() {
            let target = key.to_string();
            self.rt.update(move |_, tx| tx.scroll_into_view(&target));
            self.rt.frame(DT);
            if self.rt.try_click(key).is_err() {
                return false;
            }
        }
        self.settle();
        true
    }

    /// Clicks the element with this key, scrolling to it first if it is out of view.
    pub fn click(&mut self, key: &str) {
        if self.rt.try_click(key).is_err() {
            let target = key.to_string();
            self.rt.update(move |_, tx| tx.scroll_into_view(&target));
            self.rt.frame(DT);
            if let Err(e) = self.rt.try_click(key) {
                panic!("{e}\n{}", self.listing());
            }
        }
        self.settle();
    }

    /// Clicks the one button with this label (its words, or the name it gives a screen reader).
    pub fn click_button(&mut self, label: &str) {
        if let Err(e) = self.rt.try_click_by_role("button", label) {
            panic!("{e}\n{}", self.listing());
        }
        self.settle();
    }

    /// Whether some text on the screen is this.
    pub fn shows(&self, text: &str) -> bool {
        self.elements().iter().any(|e| e.text.as_deref() == Some(text))
    }

    pub fn press(&mut self, key: Key) {
        self.send(key, Mods::default());
    }

    /// Ctrl (⌘ on a Mac) with a letter.
    pub fn command(&mut self, letter: char) {
        self.send(Key::Command(letter), Mods { cmd: true, ctrl: true, ..Mods::default() });
    }

    fn send(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.settle();
    }

    /// Types into whatever has the keyboard.
    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.rt.key(KeyEvent { key: Key::Text(ch.to_string()), mods: Mods::default() });
            self.rt.frame(DT);
        }
        self.settle();
    }

    /// Replaces what a text field holds.
    pub fn retype(&mut self, key: &str, text: &str) {
        self.click(key);
        self.command('a');
        self.type_text(text);
    }

    /// The rows of a query on the data file, read without the app, each value as text.
    pub fn rows(&self, sql: &str) -> Vec<Vec<String>> {
        use rusqlite::types::ValueRef;
        let db = rusqlite::Connection::open_with_flags(self.folder.0.join("psa.db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("the data file");
        let mut statement = db.prepare(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
        let columns = statement.column_count();
        let rows = statement.query_map([], |r| {
            (0..columns)
                .map(|i| {
                    Ok(match r.get_ref(i)? {
                        ValueRef::Null => "null".to_string(),
                        ValueRef::Integer(v) => v.to_string(),
                        ValueRef::Real(v) => v.to_string(),
                        ValueRef::Text(v) | ValueRef::Blob(v) => String::from_utf8_lossy(v).into_owned(),
                    })
                })
                .collect::<rusqlite::Result<Vec<_>>>()
        });
        rows.and_then(Iterator::collect).unwrap_or_else(|e| panic!("{sql}: {e}"))
    }

    /// The first value of the first row; nothing when there is no row.
    pub fn one(&self, sql: &str) -> Option<String> {
        self.rows(sql).into_iter().next().and_then(|r| r.into_iter().next())
    }

    /// Records a check. The test goes on, and `finish` fails it naming every check that did not pass.
    pub fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Debug) {
        println!("{} {name}  ({detail:?})", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failed.push(format!("{name}  ({detail:?}; app error: {:?})", self.rt.state.error));
        }
    }

    pub fn finish(self) {
        assert!(self.failed.is_empty(), "checks failed:\n{}", self.failed.join("\n"));
    }

    /// The keys and buttons on the screen, for a failure message.
    fn listing(&self) -> String {
        let named = self.elements().into_iter().filter_map(|e| Some(format!("{} {:?}", e.key?, e.accessible_name.unwrap_or_default())));
        format!("app error: {:?}\non the screen:\n{}", self.rt.state.error, named.collect::<Vec<_>>().join("\n"))
    }
}
