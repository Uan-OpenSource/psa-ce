//! More ways to drive the app, and this test's own stand-ins for the dialog and for opening files.

use super::{DT, Folder, PASSWORD, SIZE, Ui};
use psa_server::psa_store::{Desk, now};
use rune::{ElementInfo, Env};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};

thread_local! {
    static PICK: RefCell<Option<String>> = const { RefCell::new(None) };
    static OPENED: RefCell<Vec<(bool, String)>> = const { RefCell::new(Vec::new()) };
}

/// The file holding what this test's next dialog answers (`PSA_PICK` in a debug build).
pub fn pick_from() -> Option<String> {
    PICK.with_borrow(Clone::clone)
}

/// The app asked for a file to be opened, or shown in its folder.
pub fn opened(show: bool, path: &str) {
    OPENED.with_borrow_mut(|o| o.push((show, path.to_string())));
}

/// A folder with new sample data, as `Ui::start` makes it.
pub(super) fn sample_folder() -> Folder {
    assert!(std::env::var_os("PSA_SERVER").is_none(), "unset PSA_SERVER before running the tests");
    let folder = Folder::new();
    seed(&folder.0);
    folder
}

pub(super) fn seed(dir: &std::path::Path) {
    let mut desk = Desk::open_dir(dir).expect("a new data file");
    desk.seed_demo(5000, now()).expect("sample data");
    desk.set_sample_password(PASSWORD, now()).expect("sample password");
}

impl Ui {
    /// The app as `main` builds it, on a folder as it stands, at its first screen.
    pub(super) fn open(folder: Folder) -> Ui {
        crate::edition::use_test_dir(folder.0.clone());
        let rt = crate::app().headless_runtime(SIZE, Env::new(true, 1.0));
        let mut ui = Ui { rt, folder, failed: Vec::new() };
        ui.settle();
        ui
    }

    /// Closes the app and opens it again on the same data.
    pub fn relaunch(&mut self) {
        // The test's process goes on, so what a process takes with it is let go of by hand.
        if let Some(host) = self.rt.state.backend.as_ref().and_then(|b| b.host()) {
            host.test_exit();
        }
        self.rt = crate::app().headless_runtime(SIZE, Env::new(true, 1.0));
        self.settle();
    }

    /// Types a name and password at the sign-in screen.
    pub fn sign_in(&mut self, who: &str, password: &str) {
        self.retype("username", who);
        self.retype("password", password);
        self.press(rune::Key::Enter);
    }

    /// The app closed and opened again, signed in as another of the sample people.
    pub fn sign_in_as(&mut self, who: &str) {
        self.relaunch();
        self.sign_in(who, PASSWORD);
        assert!(self.rt.state.me.is_some(), "{who} could not sign in: {:?}", self.rt.state.error);
    }

    /// The folder this test's app keeps everything in.
    pub fn home(&self) -> PathBuf {
        self.folder.0.clone()
    }

    /// What the next dialog answers; nothing is the person cancelling.
    pub fn pick_next(&mut self, path: &str) {
        let from = self.folder.0.join("pick");
        std::fs::write(&from, path).expect("the pick file");
        PICK.set(Some(from.to_str().expect("a text path").to_string()));
    }

    /// Whether the app asked for a file ending so to be opened, or with `show` shown.
    pub fn was_opened(&self, show: bool, ending: &str) -> bool {
        OPENED.with_borrow(|o| o.iter().any(|(s, path)| *s == show && path.ends_with(ending)))
    }

    /// Opens a screen from the side menu.
    pub fn nav(&mut self, label: &str) {
        self.click(&format!("nav-{label}"));
    }

    /// Opens a settings page afresh, by searching the menu for its name.
    pub fn settings(&mut self, name: &str) {
        self.nav("Settings");
        self.retype("settings-search", name);
        self.press(rune::Key::Enter);
    }

    /// Chooses the nth row (from 0) of the drop-down with this id.
    pub fn choose(&mut self, id: &str, n: usize) {
        self.click(&format!("pick-{id}"));
        self.click(&format!("opt-{n}"));
    }

    pub fn element(&self, key: &str) -> Option<ElementInfo> {
        self.elements().into_iter().find(|e| e.key.as_deref() == Some(key))
    }

    pub fn has(&self, key: &str) -> bool {
        self.element(key).is_some()
    }

    /// The keys on the screen that begin so, in the order drawn.
    pub fn keys(&self, start: &str) -> Vec<String> {
        self.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with(start)).collect()
    }

    /// Whether a refusal is on the screen.
    pub fn refused(&self) -> bool {
        self.has("banner-bad")
    }

    /// Clicks where the element is, whether or not it takes clicks (a locked one does not).
    pub fn poke(&mut self, key: &str) {
        let target = key.to_string();
        self.rt.update(move |_, tx| tx.scroll_into_view(&target));
        self.rt.frame(DT);
        let Some(e) = self.element(key) else { panic!("no {key}\n{}", self.listing()) };
        let [x, y, w, h] = e.rect;
        let (x, y) = (x + w / 2.0, y + h / 2.0);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.settle();
    }

    /// The filled (main) buttons whose middle is right of `x0`, by key.
    pub fn filled(&self, x0: f32) -> Vec<String> {
        let fill = crate::theme::pal(self.rt.state.light).fill;
        self.elements()
            .into_iter()
            .filter(|e| e.role == "button" && e.visible[2] > 0.0 && e.visible[3] > 0.0 && e.fill == fill && e.rect[3] >= 20.0 && e.rect[0] + e.rect[2] / 2.0 > x0)
            .map(|e| e.key.unwrap_or_default())
            .collect()
    }

    /// The key of the one element with this role whose name begins so, whatever its case.
    pub fn key_named(&self, role: &str, start: &str) -> String {
        let start = start.to_lowercase();
        let mut found = self.elements().into_iter().filter(|e| e.role == role && e.accessible_name.as_deref().is_some_and(|n| n.to_lowercase().starts_with(&start))).filter_map(|e| e.key);
        match (found.next(), found.next()) {
            (Some(key), None) => key,
            _ => panic!("not one {role} named {start:?}\n{}", self.listing()),
        }
    }

    /// Clicks the one element with this role and name, such as a tick box.
    pub fn click_named(&mut self, role: &str, name: &str) {
        if self.rt.try_click_by_role(role, name).is_err() {
            let key = self.key_named(role, name);
            self.click(&key);
        }
        self.settle();
    }

    /// Draws until the first value `sql` reads is this, or ten seconds have gone: for what the
    /// server does after it has answered.
    pub fn wait_for(&mut self, sql: &str, want: &str) {
        let limit = Instant::now() + Duration::from_secs(10);
        while self.one(sql).as_deref() != Some(want) && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(20));
            self.settle();
        }
    }

    /// The names of the elements with this role that begin so, in the order drawn.
    pub fn all_named(&self, role: &str, start: &str) -> Vec<String> {
        self.elements().into_iter().filter(|e| e.role == role).filter_map(|e| e.accessible_name).filter(|n| n.starts_with(start)).collect()
    }

    pub fn first_named(&self, role: &str, start: &str) -> String {
        match self.all_named(role, start).into_iter().next() {
            Some(name) => name,
            None => panic!("no {role} named {start:?}\n{}", self.listing()),
        }
    }

    /// Changes the data file as something outside the app would.
    pub fn write_data(&self, sql: &str) {
        let db = rusqlite::Connection::open(self.folder.0.join("psa.db")).expect("the data file");
        db.busy_timeout(std::time::Duration::from_secs(10)).expect("a wait");
        db.execute_batch(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    }

    /// The first value of the first row, as a number.
    pub fn number(&self, sql: &str) -> i64 {
        self.one(sql).and_then(|v| v.parse().ok()).unwrap_or_else(|| panic!("{sql}: no number"))
    }

    /// Whether the rows of a query are these.
    pub fn is(&self, sql: &str, want: &[&[&str]]) -> bool {
        self.rows(sql) == want.iter().map(|r| r.iter().map(|v| v.to_string()).collect::<Vec<_>>()).collect::<Vec<_>>()
    }

    /// Clicks, then checks what `sql` reads.
    pub fn change(&mut self, name: &str, key: &str, sql: &str, want: &[&[&str]]) {
        self.click(key);
        self.expect(name, sql, want);
    }

    pub fn expect(&mut self, name: &str, sql: &str, want: &[&[&str]]) {
        let (ok, got) = (self.is(sql, want), self.rows(sql));
        self.check(name, ok, got.into_iter().take(8).collect::<Vec<_>>());
    }
}
