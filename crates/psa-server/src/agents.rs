//! Agents (#131): Claude, Hermes or a script reading the PSA through the server.
//!
//! An agent is an enrolled device (`devices`) bound to a user of its own. That user has no
//! password, so nobody can sign in as it; it holds one role, and is seen and deactivated in
//! Settings > Users like anyone else. The agent never signs in: the server knows it by its
//! certificate and takes the user from its enrolment, for every request.
//!
//! An agent only reads. `guard::AGENT_READS` is checked before the role guard and applies to every
//! role. Writes wait for the audit log (#123). Every request is written to `agent-log.jsonl`
//! beside the server's settings, so it can be seen what an agent (and the model behind it) was given.

use std::io::Write;

use super::*;
use crate::devices::AgentUser;

/// The access log starts again at this size, keeping the one before it.
const LOG_MAX: u64 = 5 * 1024 * 1024;
/// The most of a request's arguments the log keeps.
const LOG_ARGS: usize = 400;

/// An agent, for Settings > Team server.
#[derive(Serialize)]
pub(crate) struct AgentView {
    name: String,
    username: String,
    role_names: Vec<String>,
    /// False: its user is deactivated (or gone), so it gets nothing.
    active: bool,
    enrolled_at: String,
    last_seen: String,
    code_by: String,
    /// What to remove it by; names may repeat.
    fingerprint: String,
}

pub(crate) fn agents(s: &Ctx) -> R<Vec<AgentView>> {
    let d = s.desk()?;
    let (users, roles) = (d.users()?, d.roles()?);
    Ok(devices::list(s.config())
        .into_iter()
        .filter_map(|x| {
            let a = x.agent?;
            let u = users.iter().find(|u| u.id == a.user_id && u.username == a.username);
            Some(AgentView {
                name: x.name,
                role_names: u.map(|u| roles.iter().filter(|r| u.role_ids.contains(&r.id)).map(|r| r.name.clone()).collect()).unwrap_or_default(),
                active: u.is_some_and(|u| u.active),
                username: a.username,
                enrolled_at: x.enrolled_at,
                last_seen: x.last_seen.unwrap_or_default(),
                code_by: x.code_by,
                fingerprint: x.fingerprint,
            })
        })
        .collect())
}

/// "Claude Code" works as the user "agent-claude-code".
fn agent_username(name: &str) -> R<String> {
    let mut slug = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.chars().take(26).collect();
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        return Err("Give the agent a name with letters in it, such as Claude.".into());
    }
    Ok(format!("agent-{slug}"))
}

/// A one-time code for an agent. Its user is made here; an agent of the same name set up before
/// gets its user back, with the role chosen now.
pub(crate) fn agent_code(s: &Ctx, name: String, role_id: Id) -> R<String> {
    let actor = s.user_id()?;
    let by = s.session_user().map(|u| u.name).unwrap_or_default();
    let username = agent_username(&name)?;
    let id = {
        let mut d = s.desk()?;
        match d.users()?.into_iter().find(|u| u.username == username) {
            // Somebody can sign in as it: then what the agent does could be a person's work.
            Some(u) if u.has_password => return Err(format!("The user {username} has a password, so a person can sign in as it. Choose another name for the agent.")),
            Some(u) => {
                d.update_user(actor, u.id, &name, &[role_id], now())?;
                if !u.active {
                    d.set_user_active(actor, u.id, true, now())?;
                }
                u.id
            }
            None => d.add_user(actor, &name, &username, None, &[role_id], now())?,
        }
    };
    devices::new_agent_code(s.config(), &name, &by, AgentUser { user_id: id, username })
}

/// Cut an agent off at its next request, and deactivate its user unless another agent uses it.
pub(crate) fn remove_agent(s: &Ctx, fingerprint: String) -> R<()> {
    let actor = s.user_id()?;
    let gone = devices::find(s.config(), &fingerprint).and_then(|d| d.agent).ok_or("That agent is not connected any more.")?;
    devices::remove(s.config(), &fingerprint)?;
    if devices::list(s.config()).iter().any(|d| d.agent.as_ref() == Some(&gone)) {
        return Ok(());
    }
    let mut d = s.desk()?;
    if d.users()?.iter().any(|u| u.id == gone.user_id && u.username == gone.username && u.active) {
        d.set_user_active(actor, gone.user_id, false, now())?;
    }
    Ok(())
}

impl Server {
    /// One request from an agent: a listed read, then the role guard, as its user.
    pub(crate) fn call_as_agent(&self, sess: &Mutex<Session>, agent: &AgentUser, cmd: &str, args: &Value) -> R<Value> {
        let r = guard::agent_may(cmd).and_then(|_| {
            let who = lk(&self.desk).current_user(agent.user_id).ok().filter(|u| u.username == agent.username);
            let who = who.ok_or("This agent's user has been deactivated or removed. Ask someone who manages users (Settings, Team server).")?;
            {
                let mut s = lk(sess);
                s.user = Some(who);
                s.last_used = Some(Instant::now());
            }
            let ctx = Ctx { srv: self, sess, data_dir: &self.data_dir, startup_note: &self.startup_note };
            check(&ctx, cmd, args).and_then(|_| dispatch(&ctx, cmd, args))
        });
        let device = lk(sess).device.as_ref().map(|d| d.0.clone()).unwrap_or_default();
        self.log_agent(&device, agent, cmd, args, r.as_ref().err());
        r
    }

    fn log_agent(&self, device: &str, agent: &AgentUser, cmd: &str, args: &Value, refused: Option<&String>) {
        static FILE: Mutex<()> = Mutex::new(());
        let _g = lk(&FILE);
        let path = self.config.join("agent-log.jsonl");
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_MAX) {
            let _ = std::fs::rename(&path, self.config.join("agent-log.previous.jsonl"));
        }
        let args: String = if args.is_null() { String::new() } else { args.to_string().chars().take(LOG_ARGS).collect() };
        let line = serde_json::json!({ "at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true), "agent": device, "user": agent.username, "cmd": cmd, "args": args, "refused": refused });
        let done = std::fs::OpenOptions::new().create(true).append(true).open(&path).and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = done {
            eprintln!("psa-server: the agent log could not be written: {e}");
        }
    }
}
