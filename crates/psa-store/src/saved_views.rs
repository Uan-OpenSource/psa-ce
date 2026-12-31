//! Saved views of a list (#97), the storage. Layout 68.
//!
//! A view is a person's own saved state of one list screen: the filter bar, the sort and the
//! columns, kept as JSON text the screen understands (the store checks only that it is JSON and
//! small). The owner may pin it (it shows as a button above the list), share it (the whole team
//! sees it and can use it, only the owner changes it) and delete it.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Transaction};

pub(crate) fn layout68(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE saved_views (
  id INTEGER PRIMARY KEY,
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  screen TEXT NOT NULL CHECK (length(screen) BETWEEN 1 AND 40),
  name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 60),
  config TEXT NOT NULL CHECK (json_valid(config) AND length(config) <= 8000),
  pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
  shared INTEGER NOT NULL DEFAULT 0 CHECK (shared IN (0, 1)),
  created_at INTEGER NOT NULL,
  UNIQUE (tech_id, screen, name)
);
CREATE INDEX saved_views_screen ON saved_views(screen, shared);
"#,
    )
}

fn check_name(name: &str) -> R<String> {
    let n = name.trim();
    if n.is_empty() {
        return Err("Give the view a name.".into());
    }
    if n.chars().count() > 60 {
        return Err("Keep the view's name to 60 characters.".into());
    }
    Ok(n.to_string())
}

fn check_config(config: &str) -> R<()> {
    if config.len() > 8000 {
        return Err("That view is too large to save.".into());
    }
    serde_json::from_str::<serde_json::Value>(config).map(|_| ()).map_err(|_| "That view could not be read; it was not saved.".to_string())
}

impl Desk {
    /// The views of one screen the person may use: their own, then the ones shared with the team.
    /// Pinned first, then by name.
    pub fn saved_views(&self, screen: &str, me: Id) -> R<Vec<SavedView>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT v.id, v.screen, v.name, v.config, v.pinned, v.shared, v.tech_id = ?2, t.name FROM saved_views v JOIN techs t ON t.id = v.tech_id
                 WHERE v.screen = ?1 AND (v.tech_id = ?2 OR v.shared = 1)
                 ORDER BY (v.tech_id = ?2) DESC, v.pinned DESC, lower(v.name), v.id",
            )
            .map_err(e)?;
        let v = st
            .query_map(params![screen, me], |r| {
                Ok(SavedView { id: r.get(0)?, screen: r.get(1)?, name: r.get(2)?, config: r.get(3)?, pinned: r.get(4)?, shared: r.get(5)?, mine: r.get(6)?, owner: r.get(7)? })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Saves a new view for `me`. A name is used once per person and screen.
    pub fn save_view(&mut self, me: Id, screen: &str, name: &str, config: &str, shared: bool, now: Ts) -> R<Id> {
        let name = check_name(name)?;
        check_config(config)?;
        let screen = screen.trim();
        if screen.is_empty() || screen.len() > 40 {
            return Err("That screen cannot keep views.".into());
        }
        let dup: i64 = self.conn.query_row("SELECT COUNT(*) FROM saved_views WHERE tech_id=?1 AND screen=?2 AND name=?3 COLLATE NOCASE", params![me, screen, name], |r| r.get(0)).map_err(e)?;
        if dup > 0 {
            return Err(format!("You already have a view called {name}. Pick another name, or update that one."));
        }
        self.conn
            .execute("INSERT INTO saved_views(tech_id, screen, name, config, shared, created_at) VALUES (?1,?2,?3,?4,?5,?6)", params![me, screen, name, config, shared, now])
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    fn own_view(&self, me: Id, id: Id) -> R<()> {
        let owner: Option<Id> = self.conn.query_row("SELECT tech_id FROM saved_views WHERE id=?1", [id], |r| r.get(0)).ok();
        match owner {
            None => Err("That view no longer exists.".into()),
            Some(o) if o != me => Err("Only the person who made a view can change it. Save your own copy instead.".into()),
            Some(_) => Ok(()),
        }
    }

    /// Replaces a view's filters, sort and columns with the current ones.
    pub fn update_view(&mut self, me: Id, id: Id, config: &str) -> R<()> {
        self.own_view(me, id)?;
        check_config(config)?;
        self.conn.execute("UPDATE saved_views SET config=?2 WHERE id=?1", params![id, config]).map_err(e)?;
        Ok(())
    }

    pub fn set_view_pinned(&mut self, me: Id, id: Id, pinned: bool) -> R<()> {
        self.own_view(me, id)?;
        self.conn.execute("UPDATE saved_views SET pinned=?2 WHERE id=?1", params![id, pinned]).map_err(e)?;
        Ok(())
    }

    pub fn set_view_shared(&mut self, me: Id, id: Id, shared: bool) -> R<()> {
        self.own_view(me, id)?;
        self.conn.execute("UPDATE saved_views SET shared=?2 WHERE id=?1", params![id, shared]).map_err(e)?;
        Ok(())
    }

    pub fn delete_view(&mut self, me: Id, id: Id) -> R<()> {
        self.own_view(me, id)?;
        self.conn.execute("DELETE FROM saved_views WHERE id=?1", [id]).map_err(e)?;
        Ok(())
    }
}
