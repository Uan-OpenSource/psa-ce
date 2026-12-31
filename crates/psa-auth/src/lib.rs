//! Passwords for PSA sign-in, adapted from Relief Desk's `relief-auth` (copied, not shared).
//!
//! What it keeps: a password is stored only as a salted Argon2id hash (equal passwords hash
//! differently); checking a password against an unknown or deactivated person runs a dummy
//! hash, so the time taken does not tell whether the username exists; five wrong entries in a
//! row lock that person for a minute, counted from the sign-in log (the caller passes the
//! counts it read from the log, so a restart does not clear a lock).
//!
//! What it does not protect: anyone who can copy the data file can read it without signing in.
//! Full protection of the data comes with the team server (Phase 2).

use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};

/// Wrong entries in a row before a person is locked.
pub const LOCK_AFTER_FAILURES: i64 = 5;
/// How long the lock lasts, in seconds.
pub const LOCK_SECS: i64 = 60;

/// The one sentence for an unknown username, a deactivated person, a person with no password
/// and a wrong password, so the screen never tells which it was.
pub const WRONG: &str = "Wrong username or password.";

/// Hashes a password (salted Argon2id, PHC string).
pub fn hash_password(secret: &str) -> Result<String, String> {
    Argon2::default()
        .hash_password(secret.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| format!("Could not hash the password: {e}"))
}

/// True when `secret` matches the stored hash. A damaged hash never matches.
pub fn verify_password(secret: &str, stored: &str) -> bool {
    match PasswordHash::new(stored) {
        Ok(p) => Argon2::default().verify_password(secret.as_bytes(), &p).is_ok(),
        Err(_) => false,
    }
}

/// A hash nobody's password matches, made once per process, for checks that must take as
/// long as a real one.
pub fn dummy_hash() -> &'static str {
    use std::sync::OnceLock;
    static H: OnceLock<String> = OnceLock::new();
    H.get_or_init(|| hash_password("not-a-real-password-for-timing").unwrap_or_default())
}

/// Runs a password check that always fails, as long as a real one.
pub fn burn_time(secret: &str) {
    let _ = verify_password(secret, dummy_hash());
}

/// Seconds left on a lock, from the log: wrong entries since the last good sign-in or password
/// change, and when the newest of them was.
pub fn lock_remaining(fails_in_a_row: i64, last_fail_at: Option<i64>, now: i64) -> Option<i64> {
    if fails_in_a_row < LOCK_AFTER_FAILURES {
        return None;
    }
    let until = last_fail_at? + LOCK_SECS;
    (now < until).then_some(until - now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_salted_and_check_only_the_right_password() {
        let a = hash_password("correct horse").unwrap();
        let b = hash_password("correct horse").unwrap();
        assert!(a.starts_with("$argon2id$"));
        assert_ne!(a, b, "equal passwords hash differently");
        assert!(!a.contains("correct horse"));
        assert!(verify_password("correct horse", &a) && verify_password("correct horse", &b));
        assert!(!verify_password("correct hors", &a));
        assert!(!verify_password("correct horse", "not a hash"));
        assert!(!verify_password("", dummy_hash()));
    }

    #[test]
    fn five_wrong_in_a_row_lock_for_a_minute() {
        assert_eq!(lock_remaining(4, Some(100), 101), None);
        assert_eq!(lock_remaining(5, Some(100), 101), Some(59));
        assert_eq!(lock_remaining(9, Some(100), 159), Some(1));
        assert_eq!(lock_remaining(5, Some(100), 160), None, "the lock ends after a minute");
        assert_eq!(lock_remaining(5, None, 160), None);
    }
}
