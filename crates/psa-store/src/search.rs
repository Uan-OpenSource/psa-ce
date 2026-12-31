//! Global search (#98): one question across tickets, clients, contacts, invoices, quotes and
//! assets, with plain SQLite LIKE. Only the kinds the caller's scope allows are even looked at.
//! Layout 70 keeps each person's menu choice (collapsed to icons or not).

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

pub(crate) fn layout70(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE tech_menu (
  tech_id INTEGER PRIMARY KEY REFERENCES techs(id),
  collapsed INTEGER NOT NULL CHECK (collapsed IN (0,1)),
  updated_at INTEGER NOT NULL
);
"#,
    )
}

/// `%text%` for LIKE with `\` escaping, so a typed % or _ means itself.
fn like(text: &str) -> String {
    let mut s = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('%');
    s
}

impl Desk {
    /// Does this person keep the menu collapsed to icons?
    pub fn menu_collapsed(&self, me: Id) -> R<bool> {
        Ok(self.conn.query_row("SELECT collapsed FROM tech_menu WHERE tech_id=?1", [me], |r| r.get::<_, i64>(0)).optional().map_err(e)?.unwrap_or(0) == 1)
    }

    pub fn set_menu_collapsed(&mut self, me: Id, collapsed: bool, now: Ts) -> R<()> {
        self.conn
            .execute("INSERT INTO tech_menu(tech_id, collapsed, updated_at) VALUES (?1,?2,?3) ON CONFLICT(tech_id) DO UPDATE SET collapsed=?2, updated_at=?3", params![me, collapsed as i64, now])
            .map_err(e)?;
        Ok(())
    }

    /// Up to `each` hits per kind, kinds in this order: tickets, clients, contacts, invoices,
    /// quotes, assets. Two characters or more; a single digit finds the ticket with that number
    /// (#129); any other shorter ask finds nothing.
    pub fn search(&self, text: &str, scope: SearchScope, each: usize) -> R<Vec<SearchHit>> {
        let t = text.trim();
        let one = t.chars().count() < 2;
        if one && !t.starts_with(|c: char| c.is_ascii_digit()) {
            return Ok(Vec::new());
        }
        // One digit is a ticket number and nothing else: no title or name matching.
        let scope = if one { SearchScope { tickets: scope.tickets, ..SearchScope::default() } } else { scope };
        let pat = if one { String::from("\u{1}") } else { like(t) };
        let limit = each as i64;
        let mut out = Vec::new();
        if scope.tickets {
            // A reference such as "T-0042", "#42" or "42" finds the ticket by its number.
            let digits: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
            let n: i64 = digits.parse().unwrap_or(-1);
            let letters: String = t.chars().filter(|c| c.is_ascii_alphabetic()).collect::<String>().to_lowercase();
            let numberish = !digits.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '#' || c == '-') && self.reference(1).to_lowercase().starts_with(&letters);
            let numpat = if one { n.to_string() } else if numberish && n >= 0 { format!("%{n}%") } else { String::from("\u{1}") };
            let mut st = self
                .conn
                .prepare("SELECT t.id, t.number, t.title, c.name, t.client_id FROM tickets t JOIN clients c ON c.id=t.client_id WHERE t.title LIKE ?1 ESCAPE '\\' OR CAST(t.number AS TEXT) LIKE ?2 ORDER BY (t.number=?3) DESC, t.updated_at DESC LIMIT ?4")
                .map_err(e)?;
            let rows = st.query_map(params![pat, numpat, n, limit], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Id>(4)?))).map_err(e)?;
            for r in rows {
                let (id, number, title, client, client_id) = r.map_err(e)?;
                out.push(SearchHit { kind: "ticket".into(), id, title: format!("{} {}", self.reference(number), title), detail: client, client_id: Some(client_id) });
            }
        }
        if scope.clients {
            let mut st = self.conn.prepare("SELECT id, name, phone FROM clients WHERE name LIKE ?1 ESCAPE '\\' ORDER BY name LIMIT ?2").map_err(e)?;
            for r in st.query_map(params![pat, limit], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))).map_err(e)? {
                let (id, name, phone) = r.map_err(e)?;
                out.push(SearchHit { kind: "client".into(), id, title: name, detail: phone, client_id: Some(id) });
            }
            let mut st = self
                .conn
                .prepare("SELECT k.id, k.name, k.email, c.name, k.client_id FROM contacts k JOIN clients c ON c.id=k.client_id WHERE k.name LIKE ?1 ESCAPE '\\' OR k.email LIKE ?1 ESCAPE '\\' ORDER BY k.name LIMIT ?2")
                .map_err(e)?;
            for r in st.query_map(params![pat, limit], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Id>(4)?))).map_err(e)? {
                let (id, name, email, client, client_id) = r.map_err(e)?;
                let detail = if email.is_empty() { client } else { format!("{client}, {email}") };
                out.push(SearchHit { kind: "contact".into(), id, title: name, detail, client_id: Some(client_id) });
            }
        }
        if scope.invoices {
            let mut st = self
                .conn
                .prepare("SELECT i.id, i.number, c.name, i.client_id FROM invoices i JOIN clients c ON c.id=i.client_id WHERE i.number LIKE ?1 ESCAPE '\\' ORDER BY i.id DESC LIMIT ?2")
                .map_err(e)?;
            for r in st.query_map(params![pat, limit], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Id>(3)?))).map_err(e)? {
                let (id, number, client, client_id) = r.map_err(e)?;
                out.push(SearchHit { kind: "invoice".into(), id, title: number, detail: client, client_id: Some(client_id) });
            }
        }
        if scope.quotes {
            let mut st = self
                .conn
                .prepare("SELECT q.id, q.number, q.title, c.name, q.client_id FROM quotes q JOIN clients c ON c.id=q.client_id WHERE q.number LIKE ?1 ESCAPE '\\' ORDER BY q.id DESC LIMIT ?2")
                .map_err(e)?;
            for r in st.query_map(params![pat, limit], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, Id>(4)?))).map_err(e)? {
                let (id, number, title, client, client_id) = r.map_err(e)?;
                out.push(SearchHit { kind: "quote".into(), id, title: format!("{number} {title}"), detail: client, client_id: Some(client_id) });
            }
        }
        if scope.assets {
            let mut st = self
                .conn
                .prepare("SELECT a.id, a.name, a.serial, a.hostname, c.name, a.client_id FROM assets a JOIN clients c ON c.id=a.client_id WHERE a.retired=0 AND (a.name LIKE ?1 ESCAPE '\\' OR a.serial LIKE ?1 ESCAPE '\\' OR a.hostname LIKE ?1 ESCAPE '\\') ORDER BY a.name LIMIT ?2")
                .map_err(e)?;
            for r in st.query_map(params![pat, limit], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, Id>(5)?))).map_err(e)? {
                let (id, name, serial, host, client, client_id) = r.map_err(e)?;
                let extra: Vec<String> = [host, serial].into_iter().filter(|s| !s.is_empty()).collect();
                let detail = if extra.is_empty() { client } else { format!("{client}, {}", extra.join(", ")) };
                out.push(SearchHit { kind: "asset".into(), id, title: name, detail, client_id: Some(client_id) });
            }
        }
        Ok(out)
    }
}
