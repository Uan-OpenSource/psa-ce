//! Level.io (#24): the rules for bringing Level's devices and alerts in. Level is polled by the
//! PSA server (a desktop cannot receive webhooks); a team server may also take Level's signed
//! webhooks when someone turns that on. Devices become assets of the client their Level group is
//! given to (the nearest group up the tree that has one); an active alert opens one ticket on the
//! Alerts board with a priority from its severity; a resolved alert adds a note and, if the
//! setting says so, resolves the ticket. Nothing here talks to Level; the server does.

use crate::{Id, Priority, Ts};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LEVEL_DEFAULT_URL: &str = "https://api.level.io/v2";
/// The `external_source` of assets that came from Level.
pub const LEVEL_SOURCE: &str = "level";
/// The board alert tickets go on (made when the first alert arrives, if there is none).
pub const ALERTS_BOARD: &str = "Alerts";
pub const LEVEL_POLL_DEFAULT_MIN: i64 = 2;
pub const LEVEL_WEBHOOK_DEFAULT_LISTEN: &str = "0.0.0.0:47321";

/// Level's settings as the screens see them. The API key and the webhook secret are never here:
/// they stay on the server, and the screens only learn whether one is kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LevelSettings {
    /// The API address, normally https://api.level.io/v2 (tests point it at a stand-in).
    pub base_url: String,
    /// Minutes between checks, 1 to 60 (default 2).
    pub poll_minutes: i64,
    /// A resolved alert also resolves its ticket (otherwise it only adds a note).
    pub resolve_tickets: bool,
    /// Team server only: take Level's webhooks as well as polling.
    pub webhook_enabled: bool,
    /// Where the team server listens for Level's webhooks ("0.0.0.0:47321").
    pub webhook_listen: String,
    /// Open tickets for alerts of at least this severity: information, warning (default) or critical (#91).
    #[serde(default = "default_alert_min")]
    pub alert_min_severity: String,
}

fn default_alert_min() -> String {
    "warning".into()
}

impl Default for LevelSettings {
    fn default() -> Self {
        LevelSettings { base_url: LEVEL_DEFAULT_URL.into(), poll_minutes: LEVEL_POLL_DEFAULT_MIN, resolve_tickets: false, webhook_enabled: false, webhook_listen: LEVEL_WEBHOOK_DEFAULT_LISTEN.into(), alert_min_severity: "warning".into() }
    }
}

/// An outside service's address: http(s), no spaces, no trailing slash.
pub fn clean_api_url(url: &str, service: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/').to_string();
    let rest = u.strip_prefix("https://").or_else(|| u.strip_prefix("http://"));
    match rest {
        Some(r) if !r.is_empty() && !r.starts_with('/') && !u.chars().any(|c| c.is_whitespace() || c.is_control()) => Ok(u),
        _ => Err(format!("The {service} API address must start with https:// (for example {}).", if service == "Level" { LEVEL_DEFAULT_URL } else { "https://app.action1.com/api/3.0" })),
    }
}

pub fn check_poll_minutes(m: i64) -> Result<i64, String> {
    if (1..=1440).contains(&m) {
        Ok(m)
    } else {
        Err("Check every 1 to 1440 minutes.".into())
    }
}

/// The settings as they will be saved, or the first thing wrong in a sentence.
pub fn validate_level_settings(s: &LevelSettings) -> Result<LevelSettings, String> {
    let base_url = clean_api_url(&s.base_url, "Level")?;
    if !(1..=60).contains(&s.poll_minutes) {
        return Err("Check Level every 1 to 60 minutes.".into());
    }
    let min = s.alert_min_severity.trim().to_ascii_lowercase();
    if !ALERT_MIN_SEVERITIES.contains(&min.as_str()) {
        return Err("Open tickets for alerts of at least information, warning or critical.".into());
    }
    let listen = s.webhook_listen.trim().to_string();
    if s.webhook_enabled && listen.parse::<std::net::SocketAddr>().is_err() {
        return Err("The webhook address is an IP address and port, such as 0.0.0.0:47321.".into());
    }
    Ok(LevelSettings { base_url, alert_min_severity: min, webhook_listen: if listen.is_empty() { LEVEL_WEBHOOK_DEFAULT_LISTEN.into() } else { listen }, ..s.clone() })
}

/// Level's severity as the ticket's priority: information Low, warning Normal, critical High,
/// emergency Urgent (anything else Normal).
pub fn level_priority(severity: &str) -> Priority {
    match severity.trim().to_ascii_lowercase().as_str() {
        "information" => Priority::Low,
        "critical" => Priority::High,
        "emergency" => Priority::Urgent,
        _ => Priority::Normal,
    }
}

/// How serious an alert is, 0 information to 3 emergency (anything else counts as a warning).
pub fn alert_severity_rank(severity: &str) -> u8 {
    match severity.trim().to_ascii_lowercase().as_str() {
        "information" | "info" => 0,
        "critical" => 2,
        "emergency" => 3,
        _ => 1,
    }
}

/// The minimum severities a connector may open tickets for (#91), lowest first.
pub const ALERT_MIN_SEVERITIES: [&str; 3] = ["information", "warning", "critical"];

/// Whether an alert of `severity` opens a ticket when tickets are opened for alerts of at least `min`.
pub fn alert_opens_ticket(severity: &str, min: &str) -> bool {
    alert_severity_rank(severity) >= alert_severity_rank(min)
}

/// Severity to priority as the screen shows it beside the setting.
pub const ALERT_PRIORITY_HINT: &str = "Each severity opens its ticket with the priority chosen in Settings > Priorities (by default information Low, warning Normal, critical High, emergency Urgent).";

pub fn level_severity_label(severity: &str) -> String {
    let s = severity.trim().to_ascii_lowercase();
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => "Unknown".into(),
    }
}

/// One alert as Level sends it (the fields the PSA uses).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LevelAlert {
    pub id: String,
    pub device_id: String,
    pub device_hostname: String,
    pub name: String,
    pub description: String,
    pub payload: String,
    pub severity: String,
    pub is_resolved: bool,
}

/// One device as Level sends it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LevelDevice {
    pub id: String,
    pub hostname: String,
    pub nickname: String,
    pub role: String,
    pub group_id: Option<String>,
    pub serial_number: String,
    /// Level's platform: "Windows", "Mac", "Linux" (or null).
    pub platform: String,
    /// Level's `last_seen_at`, as sent ("2026-12-14T12:00:00.000Z"). Level documents it as the
    /// current time while the device is online; null or empty is unknown, never "now" (#89).
    pub last_seen_at: String,
}

impl LevelDevice {
    /// The asset's name: Level's nickname when it has one, else the hostname.
    pub fn asset_name(&self) -> String {
        let n = if self.nickname.trim().is_empty() { self.hostname.trim() } else { self.nickname.trim() };
        if n.is_empty() { format!("Level device {}", self.id) } else { n.chars().take(120).collect() }
    }
    /// The device kind the node-type mapping reads (#67): Level's role ("workstation",
    /// "server", "domain_controller"), else its platform.
    pub fn device_kind(&self) -> String {
        if self.role.trim().is_empty() { self.platform.trim().to_string() } else { self.role.trim().to_string() }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LevelGroup {
    pub id: String,
    pub name: String,
    pub parent_id: Option<String>,
}

pub fn level_alert_title(a: &LevelAlert) -> String {
    let host = if a.device_hostname.trim().is_empty() { "Level device" } else { a.device_hostname.trim() };
    let name = if a.name.trim().is_empty() { "Alert" } else { a.name.trim() };
    format!("{host}: {name}").chars().take(crate::TITLE_MAX).collect()
}

pub fn level_alert_description(a: &LevelAlert) -> String {
    let mut s = format!("Level alert, severity {}: {}", level_severity_label(&a.severity), a.name.trim());
    for line in [a.description.trim(), a.payload.trim()] {
        if !line.is_empty() {
            s.push('\n');
            s.push_str(line);
        }
    }
    s.push_str(&format!("\nDevice: {} (Level id {})\nAlert id: {}", a.device_hostname.trim(), a.device_id, a.id));
    s.chars().take(crate::NOTE_MAX).collect()
}

pub fn level_resolved_note(a: &LevelAlert, resolving: bool) -> String {
    if resolving {
        format!("Level says the alert \"{}\" is resolved, so this ticket is resolved too.", a.name.trim())
    } else {
        format!("Level says the alert \"{}\" is resolved.", a.name.trim())
    }
}

/// The client a Level group's devices belong to: the group's own client, else the nearest one up
/// the tree. A loop in the parents stops the walk (no client).
pub fn level_group_client(group: Option<&str>, parents: &BTreeMap<String, Option<String>>, clients: &BTreeMap<String, Id>) -> Option<Id> {
    let mut at = group.map(str::to_string);
    let mut seen = 0;
    while let Some(g) = at {
        if let Some(c) = clients.get(&g) {
            return Some(*c);
        }
        seen += 1;
        if seen > 64 {
            return None;
        }
        at = parents.get(&g).cloned().flatten();
    }
    None
}

/// When the last check of an outside service happened and how it went, kept on the server.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct IntegrationStatus {
    pub last_try_at: Option<Ts>,
    pub last_success_at: Option<Ts>,
    /// The last failure in a sentence ("" after a success).
    pub last_error: String,
    /// What the last good check found ("12 devices, 1 new alert").
    pub last_summary: String,
}

impl IntegrationStatus {
    /// One sentence for the settings screen: what happened last, and when it last worked.
    pub fn sentence(&self, when: &dyn Fn(Ts) -> String) -> String {
        match (self.last_try_at, self.last_error.is_empty()) {
            (None, _) => "Not checked yet.".into(),
            (Some(t), true) => format!("Last checked {}: {}", when(t), if self.last_summary.is_empty() { "all well." } else { &self.last_summary }),
            (Some(t), false) => format!(
                "{} Last tried {}; last success: {}.",
                self.last_error.trim(),
                when(t),
                self.last_success_at.map(when).unwrap_or_else(|| "never".into())
            ),
        }
    }

    /// Due for another check: never tried, or `minutes` have passed since the last try.
    pub fn due(&self, minutes: i64, now: Ts) -> bool {
        self.last_try_at.is_none_or(|t| now - t >= minutes * 60 - 5)
    }
}

/// A failed HTTP call to an outside service, in a sentence. `status`: the HTTP status when the
/// service answered; `detail`: its error text, or why it could not be reached.
pub fn api_failure_sentence(service: &str, status: Option<u16>, detail: &str, url: &str) -> String {
    let detail = detail.trim();
    match status {
        Some(401) => format!("{service} refused the API key ({detail}). Check the key in Settings > {service}."),
        Some(403) => format!("{service} says the key may not read this ({detail}). Give the key read access to devices, groups and alerts."),
        Some(429) => format!("{service} asked the PSA to slow down (429). It tries again at the next check."),
        Some(s) if s >= 500 => format!("{service} had a problem on its side ({s}). It tries again at the next check."),
        Some(s) => format!("{service} answered {s} at {url} ({detail})."),
        None => format!("{service} could not be reached at {url} ({detail})."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn severity_ranks_and_the_minimum_decide_whether_a_ticket_opens() {
        use super::*;
        let all = ["information", "warning", "critical", "emergency"];
        // minimum x severity: the whole grid.
        let want = [[true, true, true, true], [false, true, true, true], [false, false, true, true]];
        for (m, row) in ALERT_MIN_SEVERITIES.iter().zip(want) {
            for (sev, w) in all.iter().zip(row) {
                assert_eq!(alert_opens_ticket(sev, m), w, "{sev} against {m}");
            }
        }
        assert!(alert_opens_ticket(" Critical ", "critical"), "case and spaces do not matter");
        assert!(alert_opens_ticket("something new", "warning"), "unknown counts as a warning");
        assert!(!alert_opens_ticket("something new", "critical"));
    }

    #[test]
    fn severity_sets_the_priority() {
        assert_eq!(level_priority("information"), Priority::Low);
        assert_eq!(level_priority("warning"), Priority::Normal);
        assert_eq!(level_priority("Critical"), Priority::High);
        assert_eq!(level_priority("emergency"), Priority::Urgent);
        assert_eq!(level_priority("something new"), Priority::Normal);
        assert_eq!(level_severity_label("critical"), "Critical");
    }

    #[test]
    fn settings_are_checked() {
        let ok = validate_level_settings(&LevelSettings { base_url: " https://api.level.io/v2/ ".into(), ..Default::default() }).unwrap();
        assert_eq!(ok.base_url, "https://api.level.io/v2");
        assert!(validate_level_settings(&LevelSettings { base_url: "api.level.io".into(), ..Default::default() }).unwrap_err().contains("https://"));
        assert!(validate_level_settings(&LevelSettings { poll_minutes: 0, ..Default::default() }).unwrap_err().contains("1 to 60"));
        assert!(validate_level_settings(&LevelSettings { poll_minutes: 61, ..Default::default() }).is_err());
        assert!(validate_level_settings(&LevelSettings { webhook_enabled: true, webhook_listen: "port 80".into(), ..Default::default() }).unwrap_err().contains("0.0.0.0:47321"));
        assert!(validate_level_settings(&LevelSettings { webhook_enabled: true, webhook_listen: "127.0.0.1:9000".into(), ..Default::default() }).is_ok());
    }

    #[test]
    fn a_group_belongs_to_the_nearest_client_up_the_tree() {
        let parents: BTreeMap<String, Option<String>> = [("acme".into(), None), ("acme-hq".into(), Some("acme".into())), ("floor2".into(), Some("acme-hq".into())), ("loop1".into(), Some("loop2".into())), ("loop2".into(), Some("loop1".into()))].into_iter().collect();
        let mut clients: BTreeMap<String, Id> = [("acme".to_string(), 7)].into_iter().collect();
        assert_eq!(level_group_client(Some("floor2"), &parents, &clients), Some(7));
        clients.insert("acme-hq".into(), 9);
        assert_eq!(level_group_client(Some("floor2"), &parents, &clients), Some(9), "the nearest wins");
        assert_eq!(level_group_client(Some("acme"), &parents, &clients), Some(7));
        assert_eq!(level_group_client(None, &parents, &clients), None, "a device in no group has no client");
        assert_eq!(level_group_client(Some("loop1"), &parents, &clients), None, "a loop ends with no client");
        assert_eq!(level_group_client(Some("unknown"), &parents, &clients), None);
    }

    #[test]
    fn alert_ticket_text() {
        let a = LevelAlert { id: "al1".into(), device_id: "d1".into(), device_hostname: "ACME-WS-01".into(), name: "Low disk space".into(), description: "Disk free < 5.0%".into(), payload: "4.37% remaining".into(), severity: "critical".into(), is_resolved: false };
        assert_eq!(level_alert_title(&a), "ACME-WS-01: Low disk space");
        let d = level_alert_description(&a);
        assert!(d.starts_with("Level alert, severity Critical: Low disk space\nDisk free < 5.0%\n4.37% remaining"), "{d}");
        assert!(d.contains("Alert id: al1"));
        assert!(level_resolved_note(&a, true).contains("resolved too"));
        let long = LevelAlert { name: "x".repeat(300), ..a.clone() };
        assert_eq!(level_alert_title(&long).chars().count(), crate::TITLE_MAX);
        let dev = LevelDevice { id: "d1".into(), hostname: "ACME-DC".into(), role: "domain_controller".into(), ..Default::default() };
        assert_eq!((dev.asset_name(), dev.device_kind()), ("ACME-DC".into(), "domain_controller".to_string()));
        let nick = LevelDevice { nickname: "Front desk".into(), role: String::new(), platform: "Windows".into(), ..dev };
        assert_eq!((nick.asset_name(), nick.device_kind()), ("Front desk".into(), "Windows".to_string()), "no role: the platform");
    }

    #[test]
    fn status_says_what_happened_and_when_it_last_worked() {
        let when = |t: Ts| format!("t{t}");
        assert_eq!(IntegrationStatus::default().sentence(&when), "Not checked yet.");
        let ok = IntegrationStatus { last_try_at: Some(10), last_success_at: Some(10), last_error: String::new(), last_summary: "3 devices.".into() };
        assert_eq!(ok.sentence(&when), "Last checked t10: 3 devices.");
        let bad = IntegrationStatus { last_try_at: Some(20), last_error: "Level refused the API key (Access denied).".into(), ..ok.clone() };
        assert_eq!(bad.sentence(&when), "Level refused the API key (Access denied). Last tried t20; last success: t10.");
        let never = IntegrationStatus { last_success_at: None, ..bad };
        assert!(never.sentence(&when).ends_with("last success: never."));
        assert!(IntegrationStatus::default().due(2, 0));
        assert!(!ok.due(2, 10 + 60) && ok.due(2, 10 + 120));
        assert!(api_failure_sentence("Level", Some(401), "Access denied", "u").contains("refused the API key"));
        assert!(api_failure_sentence("Level", None, "connection refused", "http://x").contains("could not be reached at http://x"));
        assert!(api_failure_sentence("Level", Some(503), "", "u").contains("tries again"));
    }
}

/// Which priority row each Level severity opens its ticket with (#77): information, warning,
/// critical, emergency, in that order. Stored in settings as the four ids joined by commas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelPriorityMap {
    pub ids: [Id; 4],
}

impl Default for LevelPriorityMap {
    /// The built-in rows: Low, Normal, High, Urgent.
    fn default() -> Self {
        LevelPriorityMap { ids: [Priority::Low.builtin_id(), Priority::Normal.builtin_id(), Priority::High.builtin_id(), Priority::Urgent.builtin_id()] }
    }
}

impl LevelPriorityMap {
    pub fn priority_for(&self, severity: &str) -> Id {
        self.ids[alert_severity_rank(severity) as usize]
    }
    pub fn key(&self) -> String {
        self.ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
    }
    /// A stored map; anything unreadable is the default.
    pub fn from_key(s: &str) -> LevelPriorityMap {
        let v: Vec<Id> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
        match <[Id; 4]>::try_from(v) {
            Ok(ids) if ids.iter().all(|i| *i > 0) => LevelPriorityMap { ids },
            _ => LevelPriorityMap::default(),
        }
    }
}

#[cfg(test)]
mod level_map_tests {
    use super::*;

    #[test]
    fn the_map_defaults_to_the_old_fixed_mapping_and_reads_its_own_key() {
        let d = LevelPriorityMap::default();
        for sev in ["information", "warning", "critical", "emergency", "something new"] {
            assert_eq!(d.priority_for(sev), level_priority(sev).builtin_id(), "{sev}");
        }
        let m = LevelPriorityMap { ids: [7, 2, 9, 4] };
        assert_eq!((m.priority_for("Critical"), m.priority_for("info"), m.priority_for("?")), (9, 7, 2));
        assert_eq!(LevelPriorityMap::from_key(&m.key()), m);
        assert_eq!(LevelPriorityMap::from_key("1,2"), d);
        assert_eq!(LevelPriorityMap::from_key("a,b,c,d"), d);
        assert_eq!(LevelPriorityMap::from_key("0,2,3,4"), d);
    }
}
