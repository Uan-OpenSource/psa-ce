//! Each person's own settings that follow them between computers: the theme (#128, layout 69;
//! one row per person, no row means they never chose) and their favourite reports (#106, layout
//! 71; one row per starred report).

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout69(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE tech_prefs (
  tech_id INTEGER PRIMARY KEY REFERENCES techs(id),
  theme TEXT NOT NULL CHECK (length(theme) BETWEEN 1 AND 40),
  updated_at INTEGER NOT NULL
);
"#,
    )
}

pub(crate) fn layout71(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE report_favourites (
  tech_id INTEGER NOT NULL REFERENCES techs(id),
  kind TEXT NOT NULL,
  added_at INTEGER NOT NULL,
  PRIMARY KEY (tech_id, kind)
);
"#,
    )
}

/// A theme choice is "system" (follow the computer) or a theme's id: lower-case letters, digits,
/// dashes and underscores. Which ids exist is the screen's own list (its stylesheet); the server
/// keeps only the name.
fn check_theme(theme: &str) -> R<String> {
    let t = theme.trim();
    let ok = !t.is_empty() && t.len() <= 40 && t.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if ok {
        Ok(t.to_string())
    } else {
        Err("That theme name cannot be kept.".into())
    }
}

impl Desk {
    /// The person's theme choice, or None until they choose one.
    pub fn my_theme(&self, me: Id) -> R<Option<String>> {
        self.conn.query_row("SELECT theme FROM tech_prefs WHERE tech_id=?1", [me], |r| r.get(0)).optional().map_err(e)
    }

    pub fn set_my_theme(&mut self, me: Id, theme: &str, now: Ts) -> R<()> {
        let t = check_theme(theme)?;
        self.conn
            .execute("INSERT INTO tech_prefs(tech_id, theme, updated_at) VALUES (?1,?2,?3) ON CONFLICT(tech_id) DO UPDATE SET theme=?2, updated_at=?3", params![me, t, now])
            .map_err(e)?;
        Ok(())
    }

    /// The person's starred reports, in the order of the report list.
    pub fn report_favourites(&self, me: Id) -> R<Vec<ReportKind>> {
        let mut q = self.conn.prepare("SELECT kind FROM report_favourites WHERE tech_id=?1").map_err(e)?;
        let kept = q.query_map([me], |r| r.get::<_, String>(0)).map_err(e)?.collect::<rusqlite::Result<Vec<_>>>().map_err(e)?;
        Ok(ReportKind::ALL.into_iter().filter(|k| kept.iter().any(|s| s == k.key())).collect())
    }

    /// Star or unstar a report for this person; returns their favourites as they now are.
    pub fn set_report_favourite(&mut self, me: Id, kind: ReportKind, on: bool, now: Ts) -> R<Vec<ReportKind>> {
        if on {
            self.conn.execute("INSERT OR IGNORE INTO report_favourites(tech_id, kind, added_at) VALUES (?1,?2,?3)", params![me, kind.key(), now])
        } else {
            self.conn.execute("DELETE FROM report_favourites WHERE tech_id=?1 AND kind=?2", params![me, kind.key()])
        }
        .map_err(e)?;
        self.report_favourites(me)
    }
}
