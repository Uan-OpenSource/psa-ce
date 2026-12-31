//! Action1 (#25): patch and vulnerability status per client, read-only. Action1 has no webhooks,
//! so the PSA server polls it: an OAuth 2.0 client-credentials token from the region's own host
//! (renewed before it runs out, or when Action1 refuses it), the organizations (each given to a
//! client once), each organization's managed endpoints (matched to the client's Level asset by
//! serial number, then by hostname, else added as an asset), the missing updates of endpoints
//! that miss critical ones, and the organization's vulnerabilities. Nothing is changed in Action1.

use crate::Id;
use serde::{Deserialize, Serialize};

/// The `external_source` of assets that came from Action1 (when no Level asset matched).
pub const ACTION1_SOURCE: &str = "action1";
pub const ACTION1_POLL_DEFAULT_MIN: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Action1Region {
    /// North America: app.action1.com
    #[default]
    Us,
    Eu,
    Au,
    /// Another address (tests point it at the stand-in).
    Custom,
}

impl Action1Region {
    pub const ALL: [Action1Region; 4] = [Action1Region::Us, Action1Region::Eu, Action1Region::Au, Action1Region::Custom];
    pub fn key(self) -> &'static str {
        match self {
            Action1Region::Us => "us",
            Action1Region::Eu => "eu",
            Action1Region::Au => "au",
            Action1Region::Custom => "custom",
        }
    }
    pub fn from_key(s: &str) -> Option<Action1Region> {
        Action1Region::ALL.into_iter().find(|r| r.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            Action1Region::Us => "North America (app.action1.com)",
            Action1Region::Eu => "Europe (app.eu.action1.com)",
            Action1Region::Au => "Australia (app.au.action1.com)",
            Action1Region::Custom => "Another address",
        }
    }
    /// The API's base address for the region; `custom` for Custom.
    pub fn base_url(self, custom: &str) -> String {
        match self {
            Action1Region::Us => "https://app.action1.com/api/3.0".into(),
            Action1Region::Eu => "https://app.eu.action1.com/api/3.0".into(),
            Action1Region::Au => "https://app.au.action1.com/api/3.0".into(),
            Action1Region::Custom => custom.trim().trim_end_matches('/').to_string(),
        }
    }
}

/// Action1's settings as the screens see them. The client secret is never here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action1Settings {
    pub region: Action1Region,
    /// Only for `Custom`.
    pub custom_url: String,
    /// The API credential's client id (not a secret on its own; the secret stays on the server).
    pub client_id: String,
    /// Minutes between checks, 5 to 1440 (default 60; Action1 asks for under 30 requests a minute).
    pub poll_minutes: i64,
}

impl Default for Action1Settings {
    fn default() -> Self {
        Action1Settings { region: Action1Region::Us, custom_url: String::new(), client_id: String::new(), poll_minutes: ACTION1_POLL_DEFAULT_MIN }
    }
}

pub fn validate_action1_settings(s: &Action1Settings) -> Result<Action1Settings, String> {
    if !(5..=1440).contains(&s.poll_minutes) {
        return Err("Check Action1 every 5 to 1440 minutes.".into());
    }
    let custom_url = if s.region == Action1Region::Custom { crate::clean_api_url(&s.custom_url, "Action1")? } else { String::new() };
    let client_id = s.client_id.trim().to_string();
    if client_id.chars().any(|c| c.is_whitespace() || c.is_control()) || client_id.len() > 256 {
        return Err("That does not look like an Action1 client id (no spaces; copy it again from Action1).".into());
    }
    Ok(Action1Settings { custom_url, client_id, ..s.clone() })
}

/// "SN-1 " and "sn-1" are the same serial; a blank or placeholder serial matches nothing.
fn serial_key(s: &str) -> Option<String> {
    let k = s.trim().to_ascii_uppercase();
    let junk = ["", "0", "NONE", "N/A", "DEFAULT STRING", "TO BE FILLED BY O.E.M.", "SYSTEM SERIAL NUMBER", "0123456789"];
    if junk.contains(&k.as_str()) {
        None
    } else {
        Some(k)
    }
}

/// "ACME-WS-01.acme.local" and "acme-ws-01" are the same host.
fn host_key(s: &str) -> Option<String> {
    let k = s.trim().split('.').next().unwrap_or("").to_ascii_uppercase();
    (!k.is_empty()).then_some(k)
}

/// The client's asset an Action1 endpoint is: the one with the same serial number, else the one
/// with the same hostname; an ambiguous match (two assets) matches nothing.
/// `candidates`: (asset id, serial, name).
pub fn action1_match_asset(serial: &str, hostname: &str, candidates: &[(Id, String, String)]) -> Option<Id> {
    let one = |hits: Vec<Id>| if hits.len() == 1 { Some(hits[0]) } else { None };
    if let Some(s) = serial_key(serial) {
        let hits: Vec<Id> = candidates.iter().filter(|c| serial_key(&c.1).as_deref() == Some(s.as_str())).map(|c| c.0).collect();
        if !hits.is_empty() {
            return one(hits);
        }
    }
    let h = host_key(hostname)?;
    one(candidates.iter().filter(|c| host_key(&c.2).as_deref() == Some(h.as_str())).map(|c| c.0).collect())
}

/// Action1's update severity counts as critical.
pub fn action1_is_critical(severity: &str) -> bool {
    severity.trim().eq_ignore_ascii_case("critical")
}

/// A vulnerability still to deal with (not remediated).
pub fn action1_vuln_open(status: &str) -> bool {
    let s = status.trim().to_ascii_lowercase();
    !(s.contains("remediated") && !s.contains("not")) && s != "resolved" && s != "fixed"
}

/// "9.8" as the sort key for the patch panel (highest first); unreadable is 0.
pub fn cvss_rank(score: &str) -> i64 {
    score.trim().parse::<f64>().map(|f| (f * 10.0).round() as i64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regions_have_their_own_hosts() {
        assert_eq!(Action1Region::Us.base_url(""), "https://app.action1.com/api/3.0");
        assert_eq!(Action1Region::Eu.base_url(""), "https://app.eu.action1.com/api/3.0");
        assert_eq!(Action1Region::Au.base_url("x"), "https://app.au.action1.com/api/3.0");
        assert_eq!(Action1Region::Custom.base_url(" http://127.0.0.1:9/api/3.0/ "), "http://127.0.0.1:9/api/3.0");
        assert_eq!(Action1Region::from_key("eu"), Some(Action1Region::Eu));
    }

    #[test]
    fn settings_are_checked() {
        assert!(validate_action1_settings(&Action1Settings { poll_minutes: 1, ..Default::default() }).unwrap_err().contains("5 to 1440"));
        assert!(validate_action1_settings(&Action1Settings { region: Action1Region::Custom, custom_url: "nope".into(), ..Default::default() }).unwrap_err().contains("https://"));
        assert!(validate_action1_settings(&Action1Settings { client_id: "a b".into(), ..Default::default() }).is_err());
        let ok = validate_action1_settings(&Action1Settings { client_id: " api-key-1 ".into(), custom_url: "ignored".into(), ..Default::default() }).unwrap();
        assert_eq!((ok.client_id.as_str(), ok.custom_url.as_str()), ("api-key-1", ""));
    }

    #[test]
    fn an_endpoint_matches_by_serial_then_hostname_and_never_by_guess() {
        let c = vec![(1, "SN-1".to_string(), "ACME-WS-01".to_string()), (2, "".to_string(), "ACME-DC".to_string()), (3, "To Be Filled By O.E.M.".to_string(), "ACME-LAB".to_string()), (4, "".to_string(), "acme-lab".to_string())];
        assert_eq!(action1_match_asset(" sn-1", "renamed-pc", &c), Some(1), "serial wins over hostname");
        assert_eq!(action1_match_asset("", "acme-dc.acme.local", &c), Some(2), "hostname, case and domain ignored");
        assert_eq!(action1_match_asset("SN-9", "ACME-DC", &c), Some(2), "an unknown serial falls back to the hostname");
        assert_eq!(action1_match_asset("To be filled by O.E.M.", "ACME-LAB", &c), None, "a placeholder serial matches nothing, and two hosts of that name are ambiguous");
        assert_eq!(action1_match_asset("", "", &c), None);
        assert_eq!(action1_match_asset("", "ACME-NEW", &c), None);
    }

    #[test]
    fn severity_and_status_words() {
        assert!(action1_is_critical("Critical") && !action1_is_critical("Important"));
        assert!(action1_vuln_open("New") && action1_vuln_open("Not remediated") && !action1_vuln_open("Remediated") && !action1_vuln_open("resolved"));
        assert!(cvss_rank("9.8") > cvss_rank("7.5") && cvss_rank("n/a") == 0);
    }
}
