//! Computers enrolled with a team server (#28; copied from Nummly's `devices.rs`, #35, and adapted).
//!
//! Each desktop makes its own key pair and certificate on first use; the key never leaves
//! it. Enrolling records the certificate's fingerprint under a name, after the desktop gives
//! a one-time code that someone who manages users made for it (Settings > Team server, or
//! `psa-server --enroll NAME` on the server). Only enrolled devices get answers; removing
//! a device cuts it off at its next request.
//!
//! A code is twelve letters and digits, `ABCD-EFGH-JKLM` (Nummly #131): eight random ones (the
//! secret the server checks) and four that are a check of the server's certificate fingerprint,
//! worked out from the secret (`check_of`). The desktop works the check out from the fingerprint
//! of the server it reached and goes on only when it matches, so a code proves which server made
//! it: a computer in between cannot pass itself off as the server on the first connection, since
//! it does not know the secret before the desktop has accepted it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

static FILES: Mutex<()> = Mutex::new(());

/// How long an enrolment code works, and its letters (no 0/O, 1/I).
const CODE_HOURS: i64 = 24;
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// The random part of a code and the server check after it (Nummly #131).
pub const SECRET_LEN: usize = 8;
pub const CHECK_LEN: usize = 4;
/// How often a connected computer's "last seen" is written at most, while it works.
pub const SEEN_EVERY_SECS: u64 = 5 * 60;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DeviceEntry {
    pub fingerprint: String,
    pub name: String,
    pub enrolled_at: String,
    /// Who made the code it used (a person's name, or "the server computer").
    pub code_by: String,
    /// When the computer last connected or worked (UTC), for `psa-server --list-computers`. None: not seen since this was first recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<String>,
    /// An agent (#131), not a desktop: it works as this user, reads only, and never signs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentUser>,
}

/// The user an agent works as. The username is kept beside the id, so an enrolment made for one
/// data file gives nothing in another where the id is somebody else.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct AgentUser {
    pub user_id: i64,
    pub username: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Code {
    hash: String,
    name: String,
    expires: i64,
    made_by: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<AgentUser>,
}

#[derive(Default, Serialize, Deserialize)]
struct Register {
    devices: Vec<DeviceEntry>,
    codes: Vec<Code>,
}

fn path(config: &Path) -> PathBuf {
    config.join("devices.json")
}

fn load(config: &Path) -> Register {
    std::fs::read_to_string(path(config)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(config: &Path, r: &Register) -> Result<(), String> {
    std::fs::create_dir_all(config).map_err(|e| e.to_string())?;
    let tmp = config.join("devices.json.new");
    std::fs::write(&tmp, serde_json::to_vec_pretty(r).unwrap_or_default()).map_err(|e| format!("The list of computers could not be saved: {e}"))?;
    std::fs::rename(&tmp, path(config)).map_err(|e| format!("The list of computers could not be saved: {e}"))
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A code as typed, with spaces, dashes and lower case taken out.
pub fn clean(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

fn hash(code: &str) -> String {
    Sha256::digest(clean(code).as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// The four-letter check of a server fingerprint that ends a code: from the code's secret and
/// the fingerprint, so nobody without the secret can work it out for a certificate of theirs.
/// 20 bits: a computer pretending to be the server has one chance in about a million per try.
pub fn check_of(secret: &str, server_fingerprint: &str) -> String {
    let h = Sha256::digest(format!("psa-enroll-check-v1\n{}\n{}", clean(secret), server_fingerprint.trim()).as_bytes());
    let bits = u32::from_be_bytes([h[0], h[1], h[2], h[3]]);
    (0..CHECK_LEN).map(|i| ALPHABET[((bits >> (27 - 5 * i as u32)) & 31) as usize] as char).collect()
}

/// A typed code split into its secret and its server check, or None when it is not twelve
/// letters and digits.
pub fn split(code: &str) -> Option<(String, String)> {
    let c = clean(code);
    (c.len() == SECRET_LEN + CHECK_LEN).then(|| (c[..SECRET_LEN].to_string(), c[SECRET_LEN..].to_string()))
}

/// Does this code's check match this server fingerprint?
pub fn code_matches(code: &str, server_fingerprint: &str) -> bool {
    split(code).is_some_and(|(secret, check)| check_of(&secret, server_fingerprint) == check)
}

pub fn list(config: &Path) -> Vec<DeviceEntry> {
    let _g = FILES.lock().unwrap_or_else(|p| p.into_inner());
    load(config).devices
}

pub fn find(config: &Path, fingerprint: &str) -> Option<DeviceEntry> {
    list(config).into_iter().find(|d| d.fingerprint == fingerprint)
}

/// A one-time code for a device called `name`, working for 24 hours. Shown once.
pub fn new_code(config: &Path, name: &str, made_by: &str) -> Result<String, String> {
    make_code(config, name, made_by, None)
}

/// A one-time code for an agent (#131) that will work as `user`.
pub fn new_agent_code(config: &Path, name: &str, made_by: &str, user: AgentUser) -> Result<String, String> {
    make_code(config, name, made_by, Some(user))
}

/// The one enrolled computer with this name (any case) or fingerprint.
fn pick(r: &Register, name: &str) -> Result<usize, String> {
    let want = name.trim();
    let hits: Vec<usize> = r.devices.iter().enumerate().filter(|(_, d)| d.name.trim().eq_ignore_ascii_case(want) || d.fingerprint == want).map(|(i, _)| i).collect();
    match hits.as_slice() {
        [i] => Ok(*i),
        [] => Err(format!("No computer called {want} is enrolled.")),
        _ => Err(format!("Several computers are called {want}: remove one by its fingerprint.")),
    }
}

/// Remove an enrolled computer by its name (or fingerprint), on the server computer
/// (`psa-server --remove-computer NAME`). It is cut off at its next request.
pub fn remove_named(config: &Path, name: &str) -> Result<DeviceEntry, String> {
    let _g = FILES.lock().unwrap_or_else(|p| p.into_inner());
    let mut r = load(config);
    let i = pick(&r, name)?;
    let d = r.devices.remove(i);
    save(config, &r)?;
    Ok(d)
}

/// Note that a computer connected or worked just now (written at most once a minute).
pub fn seen(config: &Path, fingerprint: &str) {
    let _g = FILES.lock().unwrap_or_else(|p| p.into_inner());
    let mut r = load(config);
    let at = chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string();
    let Some(d) = r.devices.iter_mut().find(|d| d.fingerprint == fingerprint) else { return };
    if d.last_seen.as_deref() == Some(at.as_str()) {
        return;
    }
    d.last_seen = Some(at);
    let _ = save(config, &r);
}

fn make_code(config: &Path, name: &str, made_by: &str, agent: Option<AgentUser>) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the computer a name, such as Front desk.".to_string());
    }
    // The server's own fingerprint goes into the code's check (Nummly #131).
    let server = crate::net::Identity::server(config).map_err(|e| e.to_string())?.fingerprint;
    use rand::RngExt;
    let mut rng = rand::rng();
    let raw: String = (0..SECRET_LEN).map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char).collect();
    let check = check_of(&raw, &server);
    let code = format!("{}-{}-{}", &raw[..4], &raw[4..], check);
    let _g = FILES.lock().unwrap_or_else(|p| p.into_inner());
    let mut r = load(config);
    r.codes.retain(|c| c.expires > now());
    r.codes.push(Code { hash: hash(&code), name: name.into(), expires: now() + CODE_HOURS * 3600, made_by: made_by.into(), agent });
    save(config, &r)?;
    Ok(code)
}

/// Enrol the device with this fingerprint using a code. The code works once.
pub fn redeem(config: &Path, code: &str, fingerprint: &str) -> Result<DeviceEntry, String> {
    let _g = FILES.lock().unwrap_or_else(|p| p.into_inner());
    let mut r = load(config);
    r.codes.retain(|c| c.expires > now());
    let h = hash(code);
    let Some(i) = r.codes.iter().position(|c| c.hash == h) else {
        save(config, &r)?;
        return Err("That code is not right, was used already, or is more than a day old. Ask for a new one.".to_string());
    };
    let c = r.codes.remove(i);
    r.devices.retain(|d| d.fingerprint != fingerprint);
    let d = DeviceEntry { fingerprint: fingerprint.into(), name: c.name, enrolled_at: chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string(), code_by: c.made_by, last_seen: Some(chrono::Utc::now().format("%Y-%m-%d %H:%M UTC").to_string()), agent: c.agent };
    r.devices.push(d.clone());
    save(config, &r)?;
    Ok(d)
}

/// Remove a device: it cannot connect any more, and is cut off at its next request.
pub fn remove(config: &Path, fingerprint: &str) -> Result<bool, String> {
    let _g = FILES.lock().unwrap_or_else(|p| p.into_inner());
    let mut r = load(config);
    let before = r.devices.len();
    r.devices.retain(|d| d.fingerprint != fingerprint);
    save(config, &r)?;
    Ok(r.devices.len() < before)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psa-devices-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_code_works_once_typed_loosely_and_removal_cuts_off() {
        let c = dir("once");
        let code = new_code(&c, "Front desk", "Owner").unwrap();
        assert!(redeem(&c, "WRONG-CODE", "fp1").is_err());
        let d = redeem(&c, &code.to_lowercase().replace('-', " "), "fp1").unwrap();
        assert_eq!((d.name.as_str(), d.code_by.as_str()), ("Front desk", "Owner"));
        assert!(find(&c, "fp1").is_some());
        assert!(redeem(&c, &code, "fp2").is_err(), "a code works once");
        assert!(remove(&c, "fp1").unwrap());
        assert!(find(&c, "fp1").is_none());
    }

    /// Nummly #131: a code is twelve letters and digits, the last four a check of the fingerprint
    /// of the server that made it; another server's fingerprint does not match it.
    #[test]
    fn a_code_carries_a_check_of_the_server_that_made_it() {
        let c = dir("check");
        let code = new_code(&c, "Front desk", "Owner").unwrap();
        assert_eq!(code.len(), 14, "{code}");
        assert_eq!(code.matches('-').count(), 2, "{code}");
        let mine = crate::net::Identity::server(&c).unwrap().fingerprint;
        assert!(code_matches(&code, &mine));
        assert!(code_matches(&code.to_lowercase().replace('-', " "), &mine), "typed loosely");
        let other = crate::net::Identity::server(&dir("check-other")).unwrap().fingerprint;
        assert_ne!(mine, other);
        assert!(!code_matches(&code, &other), "another server's fingerprint");
        assert!(!code_matches(&code[..9], &mine), "an old eight-letter code has no check");
        let (secret, check) = split(&code).unwrap();
        assert_eq!((secret.len(), check.len()), (SECRET_LEN, CHECK_LEN));
        // The check changes with the secret, so it cannot be worked out without it.
        assert_ne!(check_of("AAAAAAAA", &mine), check_of("AAAAAAAB", &mine));
        assert!(redeem(&c, &code, "fp1").is_ok());
    }

    /// Nummly #133: a computer is removed by its name on the server computer, and its last
    /// connection is noted.
    #[test]
    fn computers_are_removed_by_name_and_last_seen_is_kept() {
        let c = dir("named");
        let code = new_code(&c, "Laptop", "the server computer").unwrap();
        let d = redeem(&c, &code, "fpl").unwrap();
        assert!(d.last_seen.is_some(), "enrolling counts as seen");
        let mut r = load(&c);
        r.devices[0].last_seen = None;
        save(&c, &r).unwrap();
        seen(&c, "fpl");
        assert!(find(&c, "fpl").unwrap().last_seen.unwrap().ends_with("UTC"));
        assert!(remove_named(&c, "Desk").is_err());
        assert_eq!(remove_named(&c, "laptop").unwrap().name, "Laptop");
        assert!(find(&c, "fpl").is_none());
    }

    #[test]
    fn an_old_code_does_not_work() {
        let c = dir("old");
        let code = new_code(&c, "Laptop", "Owner").unwrap();
        let mut r = load(&c);
        r.codes[0].expires = now() - 1;
        save(&c, &r).unwrap();
        assert!(redeem(&c, &code, "fp").is_err());
    }

    /// Codes are kept as hashes and checked against them after an update: fixed values (SHA-256
    /// worked out elsewhere).
    #[test]
    fn hashes_and_checks_stay_as_they_are() {
        assert_eq!(hash("ab12-cd34 ef56"), "52954e5afac93f03fddc2eb8106b7855fe5f6855a88b44910a5f08eb81656a4b");
        assert_eq!(check_of("aaaa-bbbb", " ABCD 1234 "), "SXUY");
        assert_eq!(crate::net::fingerprint(b"abc"), "BA78 16BF 8F01 CFEA 4141 40DE 5DAE 2223");
    }

    #[test]
    fn codes_and_client_ids_are_random_and_well_formed() {
        let c = dir("random");
        let codes: std::collections::BTreeSet<String> = (0..20).map(|i| new_code(&c, &format!("pc{i}"), "Owner").unwrap()).collect();
        assert_eq!(codes.len(), 20);
        assert!(codes.iter().all(|x| x.bytes().all(|b| b == b'-' || ALPHABET.contains(&b))), "{codes:?}");
        let ids: std::collections::BTreeSet<String> = (0..20).map(|_| crate::net::new_client_id()).collect();
        assert_eq!(ids.len(), 20);
        assert!(ids.iter().all(|x| x.len() == 32 && x.bytes().all(|b| b.is_ascii_hexdigit())), "{ids:?}");
    }
}
