//! Templates (#78), the storage. Layout 60: `doc_templates` (the current content of every template
//! that was edited; a template with no row prints its default), `template_versions` (append-only:
//! every save, reset, restore, creation and deletion, with who and when), and the send log's new
//! kinds. What the words may be (placeholders, defaults) is `psa_core::templates`.

use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

const MAIL_KIND_CHECK_50: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey'))";
const MAIL_KIND_CHECK_60: &str = "kind TEXT NOT NULL CHECK (kind IN ('invoice','reply','reminder','test','escalation','quote','survey','credit_note','automation'))";

pub(crate) fn layout60(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE doc_templates (
  key TEXT PRIMARY KEY,
  -- A company's own email templates have a name; the built-in ones do not.
  name TEXT NOT NULL DEFAULT '',
  content TEXT NOT NULL,
  edited_by INTEGER REFERENCES techs(id),
  edited_at INTEGER NOT NULL
);
CREATE TABLE template_versions (
  id INTEGER PRIMARY KEY,
  key TEXT NOT NULL,
  name TEXT NOT NULL DEFAULT '',
  content TEXT NOT NULL,
  note TEXT NOT NULL,
  by_id INTEGER REFERENCES techs(id),
  at INTEGER NOT NULL
);
CREATE INDEX template_versions_key ON template_versions(key, id);
CREATE TRIGGER template_versions_no_update BEFORE UPDATE ON template_versions BEGIN SELECT RAISE(ABORT, 'template history is kept'); END;
CREATE TRIGGER template_versions_no_delete BEFORE DELETE ON template_versions BEGIN SELECT RAISE(ABORT, 'template history is kept'); END;
ALTER TABLE mail_log ADD COLUMN credit_note_id INTEGER REFERENCES credit_notes(id);
DROP TRIGGER mail_log_text_fixed;
CREATE TRIGGER mail_log_text_fixed BEFORE UPDATE OF to_address, subject, body, kind, invoice_id, ticket_id, quote_version_id, credit_note_id ON mail_log
BEGIN SELECT RAISE(ABORT, 'an email in the log keeps its text'); END;
"#,
    )?;
    crate::escalations::rewrite_table_check(tx, "mail_log", MAIL_KIND_CHECK_50, MAIL_KIND_CHECK_60)?;
    // Templates (#78): managers look and change, finance looks.
    crate::charges::grant_new(tx, &[(2, Area::Templates, Area::Templates.verbs()), (4, Area::Templates, &[Verb::View])])
}

/// One saved version, for the history.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplateVersion {
    pub id: Id,
    pub key: String,
    pub name: String,
    pub content: String,
    pub note: String,
    pub by: Option<Id>,
    pub by_name: String,
    pub at: Ts,
}

/// What the list needs about a template that has been edited.
#[derive(Debug, Clone, PartialEq)]
pub struct EditedTemplate {
    pub key: String,
    pub name: String,
    pub edited_by: Option<Id>,
    pub by_name: String,
    pub edited_at: Ts,
}

fn parse(key: &str) -> R<TemplateRef> {
    TemplateRef::parse(key).ok_or_else(|| "That template does not exist.".to_string())
}

impl Desk {
    fn template_row(&self, key: &str) -> R<Option<(String, String)>> {
        self.conn.query_row("SELECT name, content FROM doc_templates WHERE key=?1", [key], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(e)
    }

    /// The content in force for a template, as JSON: what was saved, or the default. A company's
    /// own email template that no longer exists is an error.
    pub fn template_content(&self, key: &str) -> R<String> {
        let r = parse(key)?;
        match self.template_row(key)? {
            Some((_, c)) => Ok(c),
            None if matches!(r, TemplateRef::Custom(_)) => Err("That email template does not exist.".into()),
            None => Ok(default_content(r)),
        }
    }

    /// The PDF template in force (the default when never edited). A saved one that no longer
    /// reads (it cannot happen through the commands) prints the default rather than failing a print.
    pub fn pdf_template(&self, kind: PdfKind) -> R<PdfTemplate> {
        let c = self.template_content(&TemplateRef::Pdf(kind).key())?;
        Ok(serde_json::from_str(&c).unwrap_or_default())
    }

    /// The email template in force for a built-in kind.
    pub fn mail_template(&self, kind: MailTemplateKind) -> R<MailTemplate> {
        let c = self.template_content(&TemplateRef::Mail(kind).key())?;
        Ok(serde_json::from_str(&c).unwrap_or_else(|_| default_mail(kind)))
    }

    /// A company's own email template by number: (its name, its content).
    pub fn custom_mail_template(&self, n: Id) -> R<(String, MailTemplate)> {
        let key = TemplateRef::Custom(n).key();
        match self.template_row(&key)? {
            Some((name, c)) => Ok((name, serde_json::from_str(&c).map_err(|_| "That email template cannot be read.".to_string())?)),
            None => Err("That email template does not exist.".into()),
        }
    }

    /// The name shown for a template: the built-in title, or the company's own name.
    pub fn template_title(&self, key: &str) -> R<String> {
        let r = parse(key)?;
        Ok(match r {
            TemplateRef::Custom(_) => self.template_row(key)?.map(|(n, _)| n).ok_or("That email template does not exist.")?,
            _ => r.title().to_string(),
        })
    }

    /// The templates that were ever edited and still exist, and the company's own emails.
    pub fn edited_templates(&self) -> R<Vec<EditedTemplate>> {
        let mut st = self.conn.prepare("SELECT key, name, edited_by, edited_at FROM doc_templates ORDER BY name COLLATE NOCASE, key").map_err(e)?;
        let v = st.query_map([], |r| {
            let by: Option<Id> = r.get(2)?;
            Ok(EditedTemplate { key: r.get(0)?, name: r.get(1)?, edited_by: by, by_name: self.tech_name(by).unwrap_or_default(), edited_at: r.get(3)? })
        }).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    fn add_version(&self, key: &str, name: &str, content: &str, note: &str, by: Option<Id>, now: Ts) -> R<()> {
        self.conn.execute("INSERT INTO template_versions(key, name, content, note, by_id, at) VALUES (?1,?2,?3,?4,?5,?6)", params![key, name, content, note, by, now]).map_err(e)?;
        Ok(())
    }

    fn put_template(&self, key: &str, name: &str, content: &str, note: &str, by: Option<Id>, now: Ts) -> R<()> {
        self.conn
            .execute(
                "INSERT INTO doc_templates(key, name, content, edited_by, edited_at) VALUES (?1,?2,?3,?4,?5)
                 ON CONFLICT(key) DO UPDATE SET content=?3, edited_by=?4, edited_at=?5",
                params![key, name, content, by, now],
            )
            .map_err(e)?;
        self.add_version(key, name, content, note, by, now)
    }

    /// Saves a template after checking it. Saving what is already in force changes nothing and
    /// adds no version. Returns whether a version was added.
    pub fn save_template(&mut self, key: &str, content: &str, by: Option<Id>, now: Ts) -> R<bool> {
        let r = parse(key)?;
        let norm = validate_content(r, content)?;
        let before = self.template_content(key)?;
        if before == norm {
            return Ok(false);
        }
        let name = self.template_row(key)?.map(|(n, _)| n).unwrap_or_default();
        let note = describe_change(r, &before, &norm);
        self.put_template(key, &name, &norm, &note, by, now)?;
        Ok(true)
    }

    /// Back to the default text. A built-in template drops its saved row; a company's own email
    /// goes back to the starting text but keeps its name. Recorded in the history either way.
    pub fn reset_template(&mut self, key: &str, by: Option<Id>, now: Ts) -> R<()> {
        let r = parse(key)?;
        let default = default_content(r);
        if self.template_content(key)? == default {
            return Err("This template already has its default text.".into());
        }
        match r {
            TemplateRef::Custom(_) => {
                let name = self.template_row(key)?.map(|(n, _)| n).unwrap_or_default();
                self.put_template(key, &name, &default, "Reset to default", by, now)
            }
            _ => {
                self.conn.execute("DELETE FROM doc_templates WHERE key=?1", [key]).map_err(e)?;
                self.add_version(key, "", &default, "Reset to default", by, now)
            }
        }
    }

    /// Makes an earlier version the current one (as a new version).
    pub fn restore_template_version(&mut self, version_id: Id, by: Option<Id>, now: Ts) -> R<String> {
        let v = self.template_version(version_id)?;
        let r = parse(&v.key)?;
        let norm = validate_content(r, &v.content).map_err(|why| format!("That version can no longer be used: {why}"))?;
        let before = self.template_content(&v.key)?;
        if before == norm {
            return Err("That version is the one in force.".into());
        }
        let name = match r {
            TemplateRef::Custom(_) => self.template_row(&v.key)?.map(|(n, _)| n).ok_or("That email template was deleted.")?,
            _ => String::new(),
        };
        let note = format!("Restored the version of {}", fmt_utc(v.at));
        if norm == default_content(r) && !matches!(r, TemplateRef::Custom(_)) {
            self.conn.execute("DELETE FROM doc_templates WHERE key=?1", [&v.key]).map_err(e)?;
            self.add_version(&v.key, "", &norm, &note, by, now)?;
        } else {
            self.put_template(&v.key, &name, &norm, &note, by, now)?;
        }
        Ok(v.key)
    }

    pub fn template_version(&self, id: Id) -> R<TemplateVersion> {
        self.conn
            .query_row("SELECT id, key, name, content, note, by_id, at FROM template_versions WHERE id=?1", [id], |r| self.version_from_row(r))
            .optional()
            .map_err(e)?
            .ok_or_else(|| "That version does not exist.".into())
    }

    fn version_from_row(&self, r: &rusqlite::Row) -> rusqlite::Result<TemplateVersion> {
        let by: Option<Id> = r.get(5)?;
        Ok(TemplateVersion { id: r.get(0)?, key: r.get(1)?, name: r.get(2)?, content: r.get(3)?, note: r.get(4)?, by, by_name: self.tech_name(by).unwrap_or_default(), at: r.get(6)? })
    }

    /// A template's history, newest first.
    pub fn template_history(&self, key: &str, limit: i64) -> R<Vec<TemplateVersion>> {
        parse(key)?;
        let mut st = self.conn.prepare("SELECT id, key, name, content, note, by_id, at FROM template_versions WHERE key=?1 ORDER BY id DESC LIMIT ?2").map_err(e)?;
        let v = st.query_map(params![key, limit.clamp(1, 500)], |r| self.version_from_row(r)).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    // ------------------------------------------------------------ the company's own emails

    fn check_custom_name(&self, name: &str, except: &str) -> R<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the email template a name.".into());
        }
        if name.chars().count() > 60 {
            return Err("The name is at most 60 characters.".into());
        }
        let taken: Option<String> = self.conn.query_row("SELECT key FROM doc_templates WHERE name=?1 COLLATE NOCASE AND key<>?2", params![name, except], |r| r.get(0)).optional().map_err(e)?;
        if taken.is_some() {
            return Err(format!("There is already an email template called {name}."));
        }
        Ok(name.to_string())
    }

    /// A new email template for automations, starting from the default text. Returns its key.
    pub fn new_custom_template(&mut self, name: &str, by: Option<Id>, now: Ts) -> R<String> {
        let name = self.check_custom_name(name, "")?;
        let used: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(CAST(substr(key, 13) AS INTEGER)), 0) FROM template_versions WHERE key LIKE 'mail.custom.%'", [], |r| r.get(0))
            .map_err(e)?;
        let key = TemplateRef::Custom(used + 1).key();
        let content = default_content(TemplateRef::Custom(used + 1));
        self.put_template(&key, &name, &content, "Created", by, now)?;
        Ok(key)
    }

    pub fn rename_custom_template(&mut self, key: &str, name: &str, by: Option<Id>, now: Ts) -> R<()> {
        if !matches!(parse(key)?, TemplateRef::Custom(_)) {
            return Err("Only your own email templates can be renamed.".into());
        }
        let content = self.template_content(key)?;
        let name = self.check_custom_name(name, key)?;
        self.conn.execute("UPDATE doc_templates SET name=?2 WHERE key=?1", params![key, name]).map_err(e)?;
        self.add_version(key, &name, &content, &format!("Renamed to {name}"), by, now)
    }

    /// Takes one of the company's own emails away (its history stays). Refused while an
    /// automation rule sends it.
    pub fn delete_custom_template(&mut self, key: &str, by: Option<Id>, now: Ts) -> R<()> {
        let r = parse(key)?;
        let TemplateRef::Custom(n) = r else { return Err("Only your own email templates can be deleted.".into()) };
        let content = self.template_content(key)?;
        let users: Vec<String> = self.automation_rules()?.into_iter().filter(|rule| rule.actions.iter().any(|a| matches!(a, AutoAction::SendEmail(v) if v.trim() == n.to_string()))).map(|rule| rule.name).collect();
        if !users.is_empty() {
            return Err(format!("This template is sent by the automation {}. Change that rule first.", users.join(", ")));
        }
        let name = self.template_row(key)?.map(|(n, _)| n).unwrap_or_default();
        self.conn.execute("DELETE FROM doc_templates WHERE key=?1", [key]).map_err(e)?;
        self.add_version(key, &name, &content, "Deleted", by, now)
    }

    /// The company's own emails: (key, number, name).
    pub fn custom_templates(&self) -> R<Vec<(String, Id, String)>> {
        let mut out = vec![];
        for t in self.edited_templates()? {
            if let Some(TemplateRef::Custom(n)) = TemplateRef::parse(&t.key) {
                out.push((t.key, n, t.name));
            }
        }
        Ok(out)
    }
}
