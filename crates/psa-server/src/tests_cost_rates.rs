//! Cost rate per tech and profit (#81) through the server: Manager and Finance see and set cost
//! rates and read Reports > Profit; a Technician is refused all of it, in Rust.

use super::tests::{sample_server, PW};
use super::*;
use serde_json::json;

const A: &str = "tttttttttttttttttttttttttttttta";
const B: &str = "ttttttttttttttttttttttttttttttb";
const C: &str = "ttttttttttttttttttttttttttttttc";

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

#[test]
fn managers_and_finance_see_and_set_cost_rates_and_a_technician_never_does() {
    let s = sample_server();
    sign_in(&s, A, "jamie"); // manager
    sign_in(&s, B, "skyler"); // finance
    sign_in(&s, C, "robin"); // technician
    let v = s.call(A, None, "cost_rates", &json!({})).unwrap();
    let people = v["people"].as_array().unwrap();
    assert_eq!(people.len(), 4);
    assert!(people.iter().all(|p| p["current"].as_str().unwrap().starts_with('$')), "the sample's rates: {v}");
    assert_eq!(v["can_set"], true);
    let avery = people.iter().find(|p| p["name"] == "Avery Tech").unwrap();
    assert_eq!(avery["rates"].as_array().unwrap().len(), 2, "a raise on Oct 1 is in the history");
    let id = avery["tech_id"].as_i64().unwrap();
    // Finance sets one from a later date; the same date again, a bad amount and a Technician are refused.
    let today = v["today"].as_str().unwrap().to_string();
    s.call(B, None, "set_cost_rate", &json!({ "techId": id, "from": today, "rate": "75.50" })).unwrap();
    let r = s.call(B, None, "set_cost_rate", &json!({ "techId": id, "from": today, "rate": "80" }));
    assert!(matches!(&r, Err(m) if m.contains("already has a cost rate")), "{r:?}");
    let r = s.call(B, None, "set_cost_rate", &json!({ "techId": id, "from": "2027-01-01", "rate": "lots" }));
    assert!(matches!(&r, Err(m) if m.contains("Cost rate")), "{r:?}");
    let now_rate = s.call(A, None, "cost_rates", &json!({})).unwrap()["people"].as_array().unwrap().iter().find(|p| p["tech_id"] == id).unwrap()["current"].clone();
    assert_eq!(now_rate, "$75.50");
    for cmd in ["cost_rates"] {
        let r = s.call(C, None, cmd, &json!({}));
        assert!(matches!(&r, Err(m) if m.contains("See costs")), "{cmd}: {r:?}");
    }
    let r = s.call(C, None, "set_cost_rate", &json!({ "techId": id, "from": "2027-01-01", "rate": "1" }));
    assert!(r.is_err());
    // The profit report: Manager and Finance read it, equal to its list; a Technician is refused.
    let rep = s.call(A, None, "report", &json!({ "kind": "profit", "from": "2026-01-01", "to": today })).unwrap();
    let rows = rep["tables"].as_array().unwrap().iter().find(|t| t["id"] == "lines").unwrap()["rows"].as_array().unwrap().len();
    assert!(rows > 0);
    assert!(s.call(B, None, "report", &json!({ "kind": "profit", "from": "2026-01-01", "to": today })).is_ok());
    let r = s.call(C, None, "report", &json!({ "kind": "profit", "from": "2026-01-01", "to": today }));
    assert!(r.is_err(), "{r:?}");
}
