//! The pointer, for the checks that drag, scroll or press a place: every place is looked up on
//! the screen when it is needed. Also a new run on the same data, and a first run.

use super::{DT, Folder, SIZE, Ui};
use crate::edition;
use rune::{ElementInfo, Env, Key, Mods};

pub type Point = (f32, f32);

/// The middle of an element.
pub fn centre(e: &ElementInfo) -> Point {
    (e.rect[0] + e.rect[2] / 2.0, e.rect[1] + e.rect[3] / 2.0)
}

impl Ui {
    /// An app nobody has signed in to, on an empty data folder: the app makes the sample data.
    pub fn first_run() -> Ui {
        assert!(std::env::var_os("PSA_SERVER").is_none(), "unset PSA_SERVER before running the tests");
        assert!(std::env::var_os("PSA_SAMPLE_PASSWORD").is_none(), "unset PSA_SAMPLE_PASSWORD before running the tests");
        let folder = Folder::new();
        edition::use_test_dir(folder.0.clone());
        let rt = crate::app().headless_runtime(SIZE, Env::new(true, 1.0));
        let mut ui = Ui { rt, folder, failed: Vec::new() };
        ui.settle();
        ui
    }

    /// A new run of the app on the same data, signed in.
    pub fn restart(&mut self, who: &str) {
        self.rt = crate::app().headless_runtime(SIZE, Env::new(true, 1.0));
        self.settle();
        self.retype("username", who);
        self.retype("password", super::PASSWORD);
        self.press(Key::Enter);
        assert!(self.rt.state.me.is_some(), "{who} could not sign in: {:?}", self.rt.state.error);
    }

    /// Ctrl+Enter.
    pub fn command_enter(&mut self) {
        self.send(Key::Enter, Mods { cmd: true, ctrl: true, ..Mods::default() });
    }

    /// A file the app keeps beside its data; empty when there is none.
    pub fn kept(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.0.join(name)).unwrap_or_default()
    }

    /// Lets what is moving come to rest: half a second, in few frames, as each is slow to draw
    /// in a debug build.
    pub fn still(&mut self) {
        for _ in 0..5 {
            self.rt.frame(0.1);
        }
        self.settle();
    }

    /// The elements on screen whose path has `within` in it and whose key is `key`, top first.
    /// A `key` ending in `*` stands for that prefix followed by a number.
    pub fn all(&self, within: &str, key: &str) -> Vec<ElementInfo> {
        let is = |k: &str| match key.strip_suffix('*') {
            Some(start) => k.strip_prefix(start).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())),
            None => k == key,
        };
        let mut out: Vec<ElementInfo> = self.elements().into_iter().filter(|e| e.path.contains(within) && e.key.as_deref().is_some_and(is)).collect();
        out.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]).then(a.rect[0].total_cmp(&b.rect[0])));
        out
    }

    /// The first of `all`.
    #[track_caller]
    pub fn find(&self, within: &str, key: &str) -> ElementInfo {
        let found = self.all(within, key).into_iter().next();
        found.unwrap_or_else(|| panic!("no {key} within {within:?}\n{}", self.listing()))
    }

    /// Where the middle of the first element with this key is.
    #[track_caller]
    pub fn at(&self, key: &str) -> Point {
        centre(&self.find("", key))
    }

    fn inside(p: Point) {
        assert!(p.0 >= 0.0 && p.1 >= 0.0 && p.0 < SIZE.0 && p.1 < SIZE.1, "{p:?} is off the window");
    }

    /// A press and release at a place.
    #[track_caller]
    pub fn click_at(&mut self, p: Point) {
        Self::inside(p);
        self.rt.pointer_move(p.0, p.1);
        self.rt.frame(DT);
        self.rt.pointer_down(p.0, p.1);
        self.rt.pointer_up(p.0, p.1);
        self.still();
    }

    /// A right-click at a place.
    #[track_caller]
    pub fn right_click_at(&mut self, p: Point) {
        Self::inside(p);
        self.rt.pointer_move(p.0, p.1);
        self.rt.frame(DT);
        self.rt.secondary_down(p.0, p.1);
        self.rt.secondary_up(p.0, p.1);
        self.still();
    }

    /// Two presses quickly, one after the other.
    pub fn double_click_at(&mut self, p: Point) {
        Self::inside(p);
        self.rt.pointer_move(p.0, p.1);
        self.rt.frame(DT);
        for _ in 0..2 {
            self.rt.pointer_down(p.0, p.1);
            self.rt.pointer_up(p.0, p.1);
        }
        self.still();
    }

    /// Picks up what is at `a` and lets it go at `b`.
    #[track_caller]
    pub fn drag(&mut self, a: Point, b: Point) {
        Self::inside(a);
        Self::inside(b);
        self.rt.pointer_move(a.0, a.1);
        self.rt.frame(DT);
        self.rt.pointer_down(a.0, a.1);
        self.rt.frame(DT);
        // Off the source, then straight to the target.
        for (x, y) in [(a.0 + 8.0, a.1), (a.0 + 16.0, a.1), (b.0 + 8.0, b.1), b] {
            self.rt.pointer_move(x, y);
            self.rt.frame(DT);
        }
        self.rt.frame(DT);
        self.rt.pointer_up(b.0, b.1);
        self.still();
    }

    /// The wheel over a place; a positive `dy` goes towards the top.
    pub fn wheel(&mut self, p: Point, dy: f32) {
        self.rt.pointer_move(p.0, p.1);
        self.rt.frame(DT);
        self.rt.wheel(p.0, p.1, dy);
        self.still();
    }
}
