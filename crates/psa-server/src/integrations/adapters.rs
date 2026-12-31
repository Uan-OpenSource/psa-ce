//! The first three connectors on the framework (#70): Level (#24), Action1 (#25) and the support
//! mailbox (#23). They came before the framework and keep their own settings tables and checks
//! (level.rs, action1.rs, intake.rs); these adapters describe them to the registry and map the
//! framework's page onto those tables, so what they do is unchanged.

use super::*;

fn b(v: bool) -> String {
    if v { "true".into() } else { "false".into() }
}

fn get<'a>(v: &'a BTreeMap<String, String>, k: &str) -> Option<&'a str> {
    v.get(k).map(String::as_str)
}

fn num(v: &BTreeMap<String, String>, k: &str, keep: i64) -> i64 {
    get(v, k).and_then(|x| x.trim().parse().ok()).unwrap_or(keep)
}

fn flag(v: &BTreeMap<String, String>, k: &str, keep: bool) -> bool {
    get(v, k).map(|x| x == "true").unwrap_or(keep)
}

fn text(v: &BTreeMap<String, String>, k: &str, keep: &str) -> String {
    get(v, k).map(str::to_string).unwrap_or_else(|| keep.to_string())
}

/// The secret typed on the page: None keeps the one kept.
fn secret<'a>(s: &'a BTreeMap<String, Option<String>>, k: &str) -> Option<&'a str> {
    s.get(k).and_then(|x| x.as_deref())
}

fn failures(srv: &Server, id: &str) -> i64 {
    lk(&srv.desk).integration_status(id).map(|x| x.1).unwrap_or(0)
}

// ------------------------------------------------------------ Level

pub(crate) struct Level;

impl Connector for Level {
    fn info(&self) -> ConnectorInfo {
        ConnectorInfo {
            id: "level",
            name: "Level".into(),
            category: IntegrationCategory::Rmm,
            description: "Level.io: devices come in as assets and alerts open tickets. Read-only; the API key stays on the server.".into(),
            fields: vec![
                FieldSpec::new("api_key", "API key", FieldKind::Secret).required().hint("A read-only API key from Level (Settings > API keys). Kept on the server and never shown again."),
                FieldSpec::new("base_url", "API address", FieldKind::Url).default(LEVEL_DEFAULT_URL).required(),
                FieldSpec::new("poll_minutes", "Minutes between checks", FieldKind::Number { min: 1, max: 60 }).default("2"),
                FieldSpec::new("resolve_tickets", "Resolve the ticket when Level resolves the alert", FieldKind::Bool).hint("Otherwise the ticket only gets a note."),
                FieldSpec::new("alert_min_severity", "Open tickets for alerts of at least", FieldKind::Choice { choices: vec![("information".into(), "Information".into()), ("warning".into(), "Warning".into()), ("critical".into(), "Critical".into())] })
                    .default("warning")
                    .hint(ALERT_PRIORITY_HINT),
                FieldSpec::new("webhook_enabled", "Take Level webhooks", FieldKind::Bool).hint("Only on a team server that Level can reach, behind an HTTPS proxy; the schedule keeps checking too."),
                FieldSpec::new("webhook_listen", "Webhook address", FieldKind::Text).default(LEVEL_WEBHOOK_DEFAULT_LISTEN),
                FieldSpec::new("webhook_secret", "Webhook signing secret", FieldKind::Secret),
            ],
            interval_field: Some("poll_minutes".into()),
            interval_default: LEVEL_POLL_DEFAULT_MIN,
            mapping: Some("Level group".into()),
            dry_run: true,
            on_by_default: true,
        }
    }

    fn test(&self, srv: &Server) -> R<String> {
        srv.level_test_run()
    }

    fn check(&self, srv: &Server, now: Ts) -> R<String> {
        srv.level_poll(now)
    }

    fn dry_run(&self, srv: &Server, _now: Ts) -> R<String> {
        srv.level_dry_run()
    }

    fn values(&self, srv: &Server) -> R<(BTreeMap<String, String>, BTreeSet<String>)> {
        let (s, key_set, secret_set, _) = lk(&srv.desk).level_settings()?;
        let v = BTreeMap::from([
            ("base_url".to_string(), s.base_url),
            ("poll_minutes".to_string(), s.poll_minutes.to_string()),
            ("resolve_tickets".to_string(), b(s.resolve_tickets)),
            ("alert_min_severity".to_string(), s.alert_min_severity),
            ("webhook_enabled".to_string(), b(s.webhook_enabled)),
            ("webhook_listen".to_string(), s.webhook_listen),
        ]);
        let mut set = BTreeSet::new();
        if key_set {
            set.insert("api_key".to_string());
        }
        if secret_set {
            set.insert("webhook_secret".to_string());
        }
        Ok((v, set))
    }

    fn save(&self, srv: &Server, values: &BTreeMap<String, String>, secrets: &BTreeMap<String, Option<String>>) -> R<()> {
        let (v, sec) = checked_values(&self.info(), values, secrets)?;
        let cur = lk(&srv.desk).level_settings()?.0;
        let s = LevelSettings {
            base_url: text(&v, "base_url", &cur.base_url),
            poll_minutes: num(&v, "poll_minutes", cur.poll_minutes),
            resolve_tickets: flag(&v, "resolve_tickets", cur.resolve_tickets),
            alert_min_severity: text(&v, "alert_min_severity", &cur.alert_min_severity),
            webhook_enabled: flag(&v, "webhook_enabled", cur.webhook_enabled),
            webhook_listen: text(&v, "webhook_listen", &cur.webhook_listen),
        };
        srv.level_save(&s, secret(&sec, "api_key"), secret(&sec, "webhook_secret"))
    }

    fn configured(&self, srv: &Server) -> R<bool> {
        Ok(!lk(&srv.desk).level_secrets()?.0.is_empty())
    }

    fn status(&self, srv: &Server) -> R<(IntegrationStatus, i64)> {
        let st = lk(&srv.desk).level_settings()?.3;
        Ok((st, failures(srv, "level")))
    }

    fn wants_run_soon(&self, srv: &Server) -> bool {
        srv.level_soon.load(Ordering::Relaxed)
    }

    fn mappings(&self, srv: &Server) -> R<Vec<IntegrationMapRow>> {
        Ok(lk(&srv.desk)
            .level_groups()?
            .into_iter()
            .map(|g| IntegrationMapRow {
                outside_id: g.id,
                outside_name: g.path,
                client_id: g.client_id,
                parent_id: g.parent_id.clone(),
                detail: format!(
                    "{} device{}; {}",
                    g.devices,
                    if g.devices == 1 { "" } else { "s" },
                    match (&g.effective_client, g.client_id) {
                        (Some(c), Some(_)) => format!("go to {c}"),
                        (Some(c), None) => format!("go to {c} (from the group above)"),
                        (None, _) => "not brought in until it has a client".into(),
                    }
                ),
            })
            .collect())
    }

    fn set_mapping_in(&self, d: &mut Desk, outside_id: &str, client: Option<Id>) -> R<()> {
        d.set_level_group_client(outside_id, client)
    }

    fn children_inherit(&self) -> bool {
        true
    }

    fn notes(&self, srv: &Server) -> Vec<String> {
        let Ok((s, ..)) = lk(&srv.desk).level_settings() else { return vec![] };
        let mut out = vec![];
        if !srv.serving.load(Ordering::Relaxed) {
            out.push("This PSA works alone, so Level is checked on its schedule; webhooks need a team server Level can reach.".to_string());
        }
        let w = srv.level_hook_text(&s);
        if !w.is_empty() {
            out.push(w);
        }
        out
    }
}

// ------------------------------------------------------------ Action1

pub(crate) struct Action1;

fn region_of(k: &str) -> Option<Action1Region> {
    Action1Region::ALL.into_iter().find(|r| r.key() == k)
}

impl Connector for Action1 {
    fn info(&self) -> ConnectorInfo {
        ConnectorInfo {
            id: "action1",
            name: "Action1".into(),
            category: IntegrationCategory::Patching,
            description: "Action1: patch status and vulnerabilities per client, read-only. The client secret stays on the server.".into(),
            fields: vec![
                FieldSpec::new("client_id", "Client id", FieldKind::Text).required().hint("The API credential's client id (Action1 > API credentials)."),
                FieldSpec::new("client_secret", "Client secret", FieldKind::Secret).required().hint("Kept on the server and never shown again."),
                FieldSpec::new("region", "Region", FieldKind::Choice { choices: Action1Region::ALL.iter().map(|r| (r.key().to_string(), r.label().to_string())).collect() }).default("us"),
                FieldSpec::new("custom_url", "Another address", FieldKind::Url).hint("Only for the region Another address."),
                FieldSpec::new("poll_minutes", "Minutes between checks", FieldKind::Number { min: 5, max: 1440 }).default("60").hint("Action1 asks for under 30 requests a minute; an hour suits most."),
            ],
            interval_field: Some("poll_minutes".into()),
            interval_default: ACTION1_POLL_DEFAULT_MIN,
            mapping: Some("Action1 organization".into()),
            dry_run: true,
            on_by_default: true,
        }
    }

    fn test(&self, srv: &Server) -> R<String> {
        srv.action1_test_run()
    }

    fn check(&self, srv: &Server, now: Ts) -> R<String> {
        srv.action1_poll(now)
    }

    fn dry_run(&self, srv: &Server, _now: Ts) -> R<String> {
        srv.action1_dry_run()
    }

    fn values(&self, srv: &Server) -> R<(BTreeMap<String, String>, BTreeSet<String>)> {
        let (s, secret_set, _) = lk(&srv.desk).action1_settings()?;
        let v = BTreeMap::from([
            ("client_id".to_string(), s.client_id),
            ("region".to_string(), s.region.key().to_string()),
            ("custom_url".to_string(), s.custom_url),
            ("poll_minutes".to_string(), s.poll_minutes.to_string()),
        ]);
        Ok((v, if secret_set { BTreeSet::from(["client_secret".to_string()]) } else { BTreeSet::new() }))
    }

    fn save(&self, srv: &Server, values: &BTreeMap<String, String>, secrets: &BTreeMap<String, Option<String>>) -> R<()> {
        let (v, sec) = checked_values(&self.info(), values, secrets)?;
        let cur = lk(&srv.desk).action1_settings()?.0;
        let s = Action1Settings {
            region: get(&v, "region").and_then(region_of).unwrap_or(cur.region),
            custom_url: text(&v, "custom_url", &cur.custom_url),
            client_id: text(&v, "client_id", &cur.client_id),
            poll_minutes: num(&v, "poll_minutes", cur.poll_minutes),
        };
        srv.action1_save(&s, secret(&sec, "client_secret"))
    }

    fn configured(&self, srv: &Server) -> R<bool> {
        let d = lk(&srv.desk);
        Ok(!d.action1_settings()?.0.client_id.trim().is_empty() && !d.action1_secret()?.is_empty())
    }

    fn status(&self, srv: &Server) -> R<(IntegrationStatus, i64)> {
        let st = lk(&srv.desk).action1_settings()?.2;
        Ok((st, failures(srv, "action1")))
    }

    fn mappings(&self, srv: &Server) -> R<Vec<IntegrationMapRow>> {
        Ok(lk(&srv.desk)
            .action1_orgs()?
            .into_iter()
            .map(|o| IntegrationMapRow {
                outside_id: o.id,
                outside_name: o.name,
                client_id: o.client_id,
                parent_id: None,
                detail: format!("{} endpoint{}{}", o.endpoints, if o.endpoints == 1 { "" } else { "s" }, if o.client_id.is_none() { "; not brought in until it has a client" } else { "" }),
            })
            .collect())
    }

    fn set_mapping_in(&self, d: &mut Desk, outside_id: &str, client: Option<Id>) -> R<()> {
        d.set_action1_org_client(outside_id, client)
    }
}

// ------------------------------------------------------------ the support mailbox

pub(crate) struct Intake;

impl Connector for Intake {
    fn info(&self) -> ConnectorInfo {
        ConnectorInfo {
            id: "intake",
            name: "Email intake".into(),
            category: IntegrationCategory::Email,
            description: "The support mailbox the server reads over IMAP: new mail opens tickets, replies thread onto them. Read-only; the password stays on the server.".into(),
            fields: vec![
                FieldSpec::new("host", "Mail server", FieldKind::Text).required().hint("imap.example.com"),
                FieldSpec::new("port", "Port", FieldKind::Number { min: 1, max: 65535 }).default("993"),
                FieldSpec::new("security", "Security", FieldKind::Choice { choices: vec![("tls".into(), "TLS".into()), ("plain".into(), "None (this computer only)".into())] }).default("tls"),
                FieldSpec::new("username", "Username", FieldKind::Text).required(),
                FieldSpec::new("password", "Password or app password", FieldKind::Secret).required().hint("Kept on the server and never shown again. Microsoft 365 and Gmail sign-in (OAuth) comes later."),
                FieldSpec::new("folder", "Folder", FieldKind::Text).default("INBOX"),
                FieldSpec::new("poll_minutes", "Minutes between checks", FieldKind::Number { min: 1, max: 60 }).default("2"),
            ],
            interval_field: Some("poll_minutes".into()),
            interval_default: INTAKE_POLL_DEFAULT_MIN,
            mapping: None,
            dry_run: false,
            on_by_default: false,
        }
    }

    fn test(&self, srv: &Server) -> R<String> {
        srv.intake_test_run()
    }

    fn check(&self, srv: &Server, now: Ts) -> R<String> {
        srv.intake_poll(now)
    }

    fn values(&self, srv: &Server) -> R<(BTreeMap<String, String>, BTreeSet<String>)> {
        let (s, pw, ..) = lk(&srv.desk).intake_settings()?;
        let v = BTreeMap::from([
            ("host".to_string(), s.host),
            ("port".to_string(), s.port.to_string()),
            ("security".to_string(), if s.security == ImapSecurity::Plain { "plain".into() } else { "tls".into() }),
            ("username".to_string(), s.username),
            ("folder".to_string(), s.folder),
            ("poll_minutes".to_string(), s.poll_minutes.to_string()),
        ]);
        Ok((v, if pw { BTreeSet::from(["password".to_string()]) } else { BTreeSet::new() }))
    }

    fn save(&self, srv: &Server, values: &BTreeMap<String, String>, secrets: &BTreeMap<String, Option<String>>) -> R<()> {
        let (v, sec) = checked_values(&self.info(), values, secrets)?;
        let mut d = lk(&srv.desk);
        let cur = d.intake_settings()?.0;
        let s = IntakeSettings {
            enabled: cur.enabled,
            host: text(&v, "host", &cur.host),
            port: num(&v, "port", cur.port),
            security: match get(&v, "security") {
                Some("plain") => ImapSecurity::Plain,
                Some("tls") => ImapSecurity::Tls,
                _ => cur.security,
            },
            username: text(&v, "username", &cur.username),
            folder: text(&v, "folder", &cur.folder),
            poll_minutes: num(&v, "poll_minutes", cur.poll_minutes),
        };
        d.set_intake_settings(&s, secret(&sec, "password"))
    }

    fn configured(&self, srv: &Server) -> R<bool> {
        let (s, pw, ..) = lk(&srv.desk).intake_settings()?;
        Ok(pw && !s.host.trim().is_empty())
    }

    fn status(&self, srv: &Server) -> R<(IntegrationStatus, i64)> {
        let st = lk(&srv.desk).intake_settings()?.2;
        Ok((st, failures(srv, "intake")))
    }

    /// The mailbox's own switch (it had one before the framework): reading on or off.
    fn enabled(&self, srv: &Server) -> R<bool> {
        Ok(lk(&srv.desk).intake_settings()?.0.enabled)
    }

    fn set_enabled(&self, srv: &Server, on: bool) -> R<()> {
        let mut d = lk(&srv.desk);
        let mut s = d.intake_settings()?.0;
        s.enabled = on;
        d.set_intake_settings(&s, None)
    }
}
