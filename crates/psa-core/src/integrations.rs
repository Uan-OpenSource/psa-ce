//! The connector framework's rules (#70): what a connector says about itself, its state in the
//! catalogue, the poll schedule with backoff, and the catalogue's search and filters. Each
//! integration (Level, Action1, the support mailbox, and later Stripe and others) registers a
//! `ConnectorInfo` on the server; the desktop draws its card and settings page from it.

use crate::Ts;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Mutex;

/// Where a connector sits in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationCategory {
    Rmm,
    Patching,
    Email,
    Accounting,
    Payments,
    Backup,
    Security,
    Documentation,
    Other,
}

impl IntegrationCategory {
    pub const ALL: [IntegrationCategory; 9] = [
        IntegrationCategory::Rmm,
        IntegrationCategory::Patching,
        IntegrationCategory::Email,
        IntegrationCategory::Accounting,
        IntegrationCategory::Payments,
        IntegrationCategory::Backup,
        IntegrationCategory::Security,
        IntegrationCategory::Documentation,
        IntegrationCategory::Other,
    ];
    pub fn label(self) -> &'static str {
        match self {
            IntegrationCategory::Rmm => "RMM",
            IntegrationCategory::Patching => "Patching",
            IntegrationCategory::Email => "Email",
            IntegrationCategory::Accounting => "Accounting",
            IntegrationCategory::Payments => "Payments",
            IntegrationCategory::Backup => "Backup",
            IntegrationCategory::Security => "Security",
            IntegrationCategory::Documentation => "Documentation",
            IntegrationCategory::Other => "Other",
        }
    }
}

/// The three permissions every connector has (#70): its settings page and card, changing its
/// settings (and switching it on or off), and running it (Test, Check now, Dry run).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationVerb {
    View,
    Change,
    Run,
}

impl IntegrationVerb {
    pub const ALL: [IntegrationVerb; 3] = [IntegrationVerb::View, IntegrationVerb::Change, IntegrationVerb::Run];
    pub fn key(self) -> &'static str {
        match self {
            IntegrationVerb::View => "view",
            IntegrationVerb::Change => "change",
            IntegrationVerb::Run => "run",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            IntegrationVerb::View => "View",
            IntegrationVerb::Change => "Change settings",
            IntegrationVerb::Run => "Run now",
        }
    }
    pub fn from_key(s: &str) -> Option<IntegrationVerb> {
        IntegrationVerb::ALL.into_iter().find(|v| v.key() == s)
    }
}

/// A connector id kept for the life of the program (ids come from the registry and from stored
/// permission keys; there are few of them, each kept once).
pub fn intern_connector_id(s: &str) -> &'static str {
    static IDS: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
    let mut ids = IDS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(x) = ids.get(s) {
        return x;
    }
    let leaked: &'static str = Box::leak(s.to_string().into_boxed_str());
    ids.insert(leaked);
    leaked
}

/// The registry's names for connector ids, for permission labels ("Level: view").
static NAMES: Mutex<std::collections::BTreeMap<&'static str, String>> = Mutex::new(std::collections::BTreeMap::new());

/// The server's registry tells the core each connector's name.
pub fn set_connector_label(id: &'static str, name: &str) {
    NAMES.lock().unwrap_or_else(|p| p.into_inner()).insert(id, name.to_string());
}

/// Every connector the server registered, by id.
pub fn registered_connectors() -> Vec<&'static str> {
    NAMES.lock().unwrap_or_else(|p| p.into_inner()).keys().copied().collect()
}

/// A connector's name, or its id when it is not registered here.
pub fn connector_label(id: &str) -> String {
    NAMES.lock().unwrap_or_else(|p| p.into_inner()).get(id).cloned().unwrap_or_else(|| id.to_string())
}

/// A connector id: lower-case letters, digits and underscores, 2 to 32 long (it is part of the
/// permission keys, "integration.level.view").
pub fn valid_connector_id(s: &str) -> bool {
    (2..=32).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && s.starts_with(|c: char| c.is_ascii_lowercase())
}

/// What kind of value a settings field holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum FieldKind {
    Text,
    /// An http(s) address.
    Url,
    /// Kept on the server, never sent to a desktop; the page shows only whether it is set.
    Secret,
    Number { min: i64, max: i64 },
    Bool,
    /// One of these (value, label).
    Choice { choices: Vec<(String, String)> },
}

/// One field of a connector's settings page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldSpec {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: FieldKind,
    /// A short sentence under the box.
    pub hint: String,
    pub default: String,
    /// Needed before the connector counts as set up.
    pub required: bool,
}

impl FieldSpec {
    pub fn new(key: &str, label: &str, kind: FieldKind) -> FieldSpec {
        FieldSpec { key: key.into(), label: label.into(), kind, hint: String::new(), default: String::new(), required: false }
    }
    pub fn hint(mut self, h: &str) -> Self {
        self.hint = h.into();
        self
    }
    pub fn default(mut self, d: &str) -> Self {
        self.default = d.into();
        self
    }
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    pub fn secret(&self) -> bool {
        self.kind == FieldKind::Secret
    }
    /// The value checked as this field takes it, or why not ("" is blank and allowed unless
    /// required, which is checked when the connector runs).
    pub fn check(&self, v: &str) -> Result<String, String> {
        let t = v.trim();
        match &self.kind {
            FieldKind::Text | FieldKind::Secret => Ok(t.to_string()),
            FieldKind::Url if t.is_empty() => Ok(String::new()),
            FieldKind::Url => crate::clean_api_url(t, &self.label),
            FieldKind::Number { min, max } => match t.parse::<i64>() {
                Ok(n) if n >= *min && n <= *max => Ok(n.to_string()),
                _ => Err(format!("{}: a whole number from {min} to {max}.", self.label)),
            },
            FieldKind::Bool => match t {
                "true" | "1" | "yes" => Ok("true".into()),
                "" | "false" | "0" | "no" => Ok("false".into()),
                _ => Err(format!("{}: yes or no.", self.label)),
            },
            FieldKind::Choice { choices } => choices.iter().find(|(k, _)| k == t).map(|(k, _)| k.clone()).ok_or_else(|| format!("{}: choose one of the list.", self.label)),
        }
    }
}

/// What a connector says about itself in the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectorInfo {
    pub id: &'static str,
    pub name: String,
    pub category: IntegrationCategory,
    pub description: String,
    pub fields: Vec<FieldSpec>,
    /// The field holding the minutes between checks (None: it is not run on a schedule).
    pub interval_field: Option<String>,
    /// The minutes between checks when that field is blank.
    pub interval_default: i64,
    /// What the outside service's org or group is called, when it maps them to clients
    /// ("Level group", "Action1 organization"); None: no mapping table.
    pub mapping: Option<String>,
    /// Whether it has a dry run (reads from the service and says what a check would do).
    pub dry_run: bool,
    /// Switched on until someone switches it off (the first three were always on).
    pub on_by_default: bool,
}

/// A connector's state in the catalogue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationState {
    /// Set up and working (or set up and not checked yet).
    Connected,
    /// The last run failed.
    Failing,
    /// Switched off: never runs; its settings are kept.
    Off,
    /// Not set up yet.
    NotSetUp,
}

impl IntegrationState {
    pub fn of(enabled: bool, configured: bool, failing: bool) -> IntegrationState {
        match (configured, enabled, failing) {
            (false, _, _) => IntegrationState::NotSetUp,
            (true, false, _) => IntegrationState::Off,
            (true, true, true) => IntegrationState::Failing,
            (true, true, false) => IntegrationState::Connected,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            IntegrationState::Connected => "Connected",
            IntegrationState::Failing => "Failing",
            IntegrationState::Off => "Switched off",
            IntegrationState::NotSetUp => "Not set up",
        }
    }
    /// The catalogue's order: connected and failing first, then switched off, then the rest.
    pub fn rank(self) -> u8 {
        match self {
            IntegrationState::Failing => 0,
            IntegrationState::Connected => 1,
            IntegrationState::Off => 2,
            IntegrationState::NotSetUp => 3,
        }
    }
}

/// The catalogue's filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationFilter {
    #[default]
    All,
    Connected,
    Failing,
    /// Not set up, or switched off.
    Available,
}

impl IntegrationFilter {
    pub fn keeps(self, s: IntegrationState) -> bool {
        match self {
            IntegrationFilter::All => true,
            IntegrationFilter::Connected => s == IntegrationState::Connected,
            IntegrationFilter::Failing => s == IntegrationState::Failing,
            IntegrationFilter::Available => matches!(s, IntegrationState::NotSetUp | IntegrationState::Off),
        }
    }
}

/// Whether a catalogue card matches the search box (name, category or description, any case).
pub fn integration_matches(text: &str, name: &str, category: IntegrationCategory, description: &str) -> bool {
    let t = text.trim().to_lowercase();
    t.is_empty() || name.to_lowercase().contains(&t) || category.label().to_lowercase().contains(&t) || description.to_lowercase().contains(&t)
}

/// The longest a failing connector waits between tries: a day.
pub const BACKOFF_CAP_MIN: i64 = 24 * 60;

/// Minutes until the next scheduled run: the interval, doubled for each failure in a row (at
/// most 16 times, and never more than a day), so a service that is down is not hammered.
pub fn backoff_minutes(interval_min: i64, failures_in_a_row: i64) -> i64 {
    let interval = interval_min.max(1);
    let factor = 1i64 << failures_in_a_row.clamp(0, 4);
    (interval * factor).min(BACKOFF_CAP_MIN.max(interval))
}

/// Whether a scheduled run is due: never tried, or the (backed-off) interval has passed since the
/// last try. Five seconds of slack for the schedule's own beat.
pub fn integration_due(last_try: Option<Ts>, interval_min: i64, failures_in_a_row: i64, now: Ts) -> bool {
    last_try.is_none_or(|t| now - t >= backoff_minutes(interval_min, failures_in_a_row) * 60 - 5)
}

/// Runs are kept this many days, then pruned.
pub const RUN_LOG_DAYS: i64 = 90;

/// What started a run, for the run log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    /// The server's schedule.
    Schedule,
    /// Check now.
    Check,
    Test,
    DryRun,
}

impl RunKind {
    pub fn key(self) -> &'static str {
        match self {
            RunKind::Schedule => "schedule",
            RunKind::Check => "check",
            RunKind::Test => "test",
            RunKind::DryRun => "dry_run",
        }
    }
    pub fn from_key(s: &str) -> RunKind {
        match s {
            "check" => RunKind::Check,
            "test" => RunKind::Test,
            "dry_run" => RunKind::DryRun,
            _ => RunKind::Schedule,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            RunKind::Schedule => "Schedule",
            RunKind::Check => "Check now",
            RunKind::Test => "Test",
            RunKind::DryRun => "Dry run",
        }
    }
    /// Test and dry run change nothing, so they do not move the schedule or the failure count.
    pub fn counts_for_schedule(self) -> bool {
        matches!(self, RunKind::Schedule | RunKind::Check)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_per_failure_up_to_a_day() {
        assert_eq!(backoff_minutes(2, 0), 2);
        assert_eq!(backoff_minutes(2, 1), 4);
        assert_eq!(backoff_minutes(2, 3), 16);
        assert_eq!(backoff_minutes(2, 9), 32, "at most 16 times");
        assert_eq!(backoff_minutes(120, 4), 1440, "never more than a day");
        assert_eq!(backoff_minutes(1440, 3), 1440);
        assert!(integration_due(None, 60, 0, 0));
        assert!(!integration_due(Some(1000), 2, 0, 1000 + 60));
        assert!(integration_due(Some(1000), 2, 0, 1000 + 120));
        assert!(!integration_due(Some(1000), 2, 2, 1000 + 120), "two failures: 8 minutes");
        assert!(integration_due(Some(1000), 2, 2, 1000 + 480));
    }

    #[test]
    fn state_filter_and_order() {
        assert_eq!(IntegrationState::of(true, false, false), IntegrationState::NotSetUp);
        assert_eq!(IntegrationState::of(false, true, true), IntegrationState::Off, "switched off wins over failing");
        assert_eq!(IntegrationState::of(true, true, true), IntegrationState::Failing);
        assert_eq!(IntegrationState::of(true, true, false), IntegrationState::Connected);
        assert!(IntegrationFilter::Available.keeps(IntegrationState::Off) && IntegrationFilter::Available.keeps(IntegrationState::NotSetUp));
        assert!(!IntegrationFilter::Connected.keeps(IntegrationState::Failing));
        assert!(IntegrationState::Failing.rank() < IntegrationState::Connected.rank() && IntegrationState::Connected.rank() < IntegrationState::NotSetUp.rank());
        assert!(integration_matches("rmm", "Level", IntegrationCategory::Rmm, ""));
        assert!(integration_matches("ALERTS", "Level", IntegrationCategory::Rmm, "devices and alerts"));
        assert!(!integration_matches("stripe", "Level", IntegrationCategory::Rmm, "devices"));
    }

    #[test]
    fn fields_check_their_values() {
        let n = FieldSpec::new("poll", "Minutes between checks", FieldKind::Number { min: 1, max: 60 });
        assert_eq!(n.check(" 5 ").unwrap(), "5");
        assert!(n.check("0").unwrap_err().contains("from 1 to 60"));
        let u = FieldSpec::new("url", "API address", FieldKind::Url);
        assert_eq!(u.check("https://x.example/v2/").unwrap(), "https://x.example/v2");
        assert!(u.check("ftp://x").is_err());
        let b = FieldSpec::new("on", "On", FieldKind::Bool);
        assert_eq!((b.check("yes").unwrap(), b.check("").unwrap()), ("true".into(), "false".into()));
        let c = FieldSpec::new("region", "Region", FieldKind::Choice { choices: vec![("us".into(), "US".into())] });
        assert!(c.check("eu").is_err());
        assert!(valid_connector_id("level") && valid_connector_id("test_crm2") && !valid_connector_id("Level") && !valid_connector_id("a.b") && !valid_connector_id("9x"));
        assert!(std::ptr::eq(intern_connector_id("zz_one"), intern_connector_id(&String::from("zz_one"))));
    }
}
