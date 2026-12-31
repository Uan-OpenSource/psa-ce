//! Starts the stand-ins for `scripts/check.py` and prints where they listen, as one JSON line:
//! `{"level": ".../v2", "level_control": "...", "action1": ".../api/3.0", "action1_control": "...",
//!   "imap_port": 12345, "imap_control": "..."}`. Runs until killed. Test values only: the key,
//! client id, secret, mailbox user and password are whatever the caller passes.
//!
//!   psa-standin [--level-key KEY] [--action1-id ID --action1-secret SECRET] [--imap-user U --imap-password P] [--stripe-key K]

use psa_standin::action1::FakeAction1;
use psa_standin::imap::FakeImap;
use psa_standin::level::FakeLevel;
use psa_standin::stripe::FakeStripe;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let opt = |name: &str, def: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| def.to_string());
    let level = FakeLevel::start(&opt("--level-key", "standin-level-key"));
    let action1 = FakeAction1::start(&opt("--action1-id", "standin-action1-id"), &opt("--action1-secret", "standin-action1-secret"));
    let imap = FakeImap::start(&opt("--imap-user", "help@standin.example"), &opt("--imap-password", "standin-imap-password"));
    let stripe = FakeStripe::start(&opt("--stripe-key", "sk_test_standin"));
    println!(
        "{}",
        serde_json::json!({
            "level": level.base_url(), "level_control": level.http.url(),
            "action1": action1.base_url(), "action1_control": action1.http.url(),
            "imap_port": imap.port(), "imap_control": imap.control.url(),
            "stripe": stripe.base_url(), "stripe_control": stripe.http.url(),
        })
    );
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
