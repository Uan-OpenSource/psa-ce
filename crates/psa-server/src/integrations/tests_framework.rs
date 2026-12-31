//! The connector framework (#70), proved with a fourth, test-only connector written the way a new
//! one is: this module alone, registered with `Server::with_connectors`. Nothing outside it
//! changes, and it appears in the catalogue, gets a settings page, a row in the roles grid with
//! permissions handed out like the others, runs on the schedule with backoff, logs its runs,
//! maps its orgs to clients, has a dry run, and never runs while switched off.

use super::*;
use crate::tests::PW;
use serde_json::json;
use std::sync::Mutex as StdMutex;

// ------------------------------------------------------------ the connector and its stand-in

/// The stand-in for the outside service: what a real connector would reach over HTTP.
#[derive(Default)]
struct FakeCrm {
    orgs: Vec<(String, String)>,
    down: bool,
    calls: usize,
    token_seen: String,
}

struct DemoCrm {
    fake: Arc<StdMutex<FakeCrm>>,
}

impl DemoCrm {
    fn call(&self, srv: &Server) -> R<Vec<(String, String)>> {
        let token = lk(&srv.desk).integration_secret("demo_crm", "api_token")?;
        let mut f = self.fake.lock().unwrap();
        f.calls += 1;
        f.token_seen = token;
        if f.down {
            return Err("Demo CRM had a problem on its side (503). It tries again later.".into());
        }
        Ok(f.orgs.clone())
    }
}

impl Connector for DemoCrm {
    fn info(&self) -> ConnectorInfo {
        ConnectorInfo {
            id: "demo_crm",
            name: "Demo CRM".into(),
            category: IntegrationCategory::Documentation,
            description: "A test-only connector: reads organizations from a stand-in.".into(),
            fields: vec![
                FieldSpec::new("base_url", "API address", FieldKind::Url).required().default("https://crm.example/api"),
                FieldSpec::new("api_token", "API token", FieldKind::Secret).required(),
                FieldSpec::new("poll_minutes", "Minutes between checks", FieldKind::Number { min: 1, max: 60 }).default("5"),
            ],
            interval_field: Some("poll_minutes".into()),
            interval_default: 5,
            mapping: Some("CRM organization".into()),
            dry_run: true,
            on_by_default: false,
        }
    }

    fn test(&self, srv: &Server) -> R<String> {
        let n = self.call(srv)?.len();
        Ok(format!("Connected to Demo CRM: {n} organizations."))
    }

    fn check(&self, srv: &Server, now: Ts) -> R<String> {
        let orgs = self.call(srv)?;
        lk(&srv.desk).integration_mappings_seen("demo_crm", &orgs, now)?;
        let mapped = self.mappings(srv)?.iter().filter(|m| m.client_id.is_some()).count();
        Ok(format!("{} organizations, {mapped} with a client.", orgs.len()))
    }

    fn dry_run(&self, srv: &Server, _now: Ts) -> R<String> {
        let orgs = self.call(srv)?;
        let known = self.mappings(srv)?.len();
        Ok(format!("Dry run, nothing changed: {} organizations, {} new here.", orgs.len(), orgs.len().saturating_sub(known)))
    }
}

// ------------------------------------------------------------ the tests

const A: &str = "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0";
const M: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";
const T: &str = "c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0";
const F: &str = "d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0";

fn server_with_demo() -> (Arc<Server>, Arc<StdMutex<FakeCrm>>) {
    let fake = Arc::new(StdMutex::new(FakeCrm { orgs: vec![("o1".into(), "Acme HQ".into()), ("o2".into(), "Beta Ltd".into())], ..Default::default() }));
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(60, now()).unwrap();
    d.set_sample_password(PW, now()).unwrap();
    let cfg = std::env::temp_dir().join(format!("psa-server-demo-{}-{:?}", std::process::id(), std::thread::current().id()));
    let s = Server::with_connectors(d, "memory".into(), cfg, None, vec![Arc::new(DemoCrm { fake: fake.clone() })]);
    for (c, u) in [(A, "avery"), (M, "jamie"), (T, "robin"), (F, "skyler")] {
        s.call(c, None, "sign_in", &json!({ "username": u, "password": PW })).unwrap();
    }
    (s, fake)
}

fn card<'a>(cat: &'a Value, id: &str) -> Option<&'a Value> {
    cat["cards"].as_array().unwrap().iter().find(|c| c["id"] == id)
}

fn catalogue(s: &Server, who: &str, args: Value) -> Value {
    s.call(who, None, "integrations", &args).unwrap()
}

#[test]
fn a_fourth_connector_appears_in_the_catalogue_settings_and_roles() {
    let (s, _) = server_with_demo();
    let cat = catalogue(&s, A, json!({}));
    let names: Vec<&str> = cat["cards"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    for n in ["Level", "Action1", "Email intake", "Demo CRM"] {
        assert!(names.contains(&n), "{names:?}");
    }
    let demo = card(&cat, "demo_crm").unwrap();
    assert_eq!((demo["state"].as_str(), demo["category_label"].as_str()), (Some("not_set_up"), Some("Documentation")));
    // Search, filter and category.
    let found = catalogue(&s, A, json!({ "text": "organizations" }));
    assert_eq!(found["cards"].as_array().unwrap().len(), 1);
    assert!(card(&catalogue(&s, A, json!({ "filter": "available" })), "demo_crm").is_some());
    assert!(card(&catalogue(&s, A, json!({ "filter": "connected" })), "demo_crm").is_none());
    assert_eq!(catalogue(&s, A, json!({ "category": "rmm" }))["cards"].as_array().unwrap().len(), 1);
    // Its settings page, drawn from its fields.
    let page = s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap();
    let fields: Vec<(&str, &str)> = page["fields"].as_array().unwrap().iter().map(|f| (f["key"].as_str().unwrap(), f["kind"].as_str().unwrap())).collect();
    assert_eq!(fields, vec![("base_url", "url"), ("api_token", "secret"), ("poll_minutes", "number")]);
    assert_eq!(page["mapping_label"], "CRM organization");
    // The roles grid lists it, and its permissions went to the same roles as Level's.
    let roles = s.call(A, None, "roles", &json!({})).unwrap();
    let row = roles["catalog"]["integrations"].as_array().unwrap().iter().find(|r| r["key"] == "demo_crm").unwrap().clone();
    assert_eq!(row["cells"], json!(["integration.demo_crm.view", "integration.demo_crm.change", "integration.demo_crm.run"]));
    assert_eq!(roles["catalog"]["integration_verbs"], json!(["View", "Change settings", "Run now"]));
    assert!(s.call(M, None, "integration", &json!({ "id": "demo_crm" })).is_ok(), "Manager may look");
    let e = s.call(M, None, "save_integration", &json!({ "id": "demo_crm", "values": {}, "secrets": {} })).unwrap_err();
    assert!(e.contains("Demo CRM: Change settings"), "{e}");
    assert!(s.call(T, None, "integration", &json!({ "id": "demo_crm" })).unwrap_err().contains("Demo CRM: View"));
    assert!(card(&catalogue(&s, T, json!({})), "demo_crm").is_none(), "the catalogue shows only what the person may view");
    assert!(s.call(A, None, "integration", &json!({ "id": "nope" })).unwrap_err().contains("no integration called nope"));
    // An admin's own permission list names it, so the screens show it.
    let me = s.call(A, None, "auth_state", &json!({})).unwrap();
    assert!(me.to_string().contains("integration.demo_crm.run"), "admin keys");
}

#[test]
fn secrets_stay_on_the_server_and_the_switch_stops_every_run() {
    let (s, fake) = server_with_demo();
    s.call(A, None, "save_integration", &json!({ "id": "demo_crm", "values": { "base_url": "https://crm.example/api/", "poll_minutes": "5" }, "secrets": { "api_token": "tok-SECRET-1" } })).unwrap();
    assert!(s.call(A, None, "save_integration", &json!({ "id": "demo_crm", "values": { "poll_minutes": "0" }, "secrets": {} })).unwrap_err().contains("from 1 to 60"));
    assert!(s.call(A, None, "save_integration", &json!({ "id": "demo_crm", "values": { "nope": "1" }, "secrets": {} })).is_err());
    let page = s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap();
    assert!(!page.to_string().contains("tok-SECRET-1"), "the secret never leaves the server");
    let tok = page["fields"].as_array().unwrap().iter().find(|f| f["key"] == "api_token").unwrap().clone();
    assert_eq!((tok["set"].as_bool(), tok["value"].as_str()), (Some(true), Some("")));
    assert_eq!(page["fields"][0]["value"], "https://crm.example/api", "the address is cleaned");
    // Off by default: set up but switched off, never runs.
    assert_eq!(page["card"]["state"], "off");
    let t0 = now();
    s.tick(t0);
    assert_eq!(fake.lock().unwrap().calls, 0, "switched off: the schedule never runs it");
    assert!(s.call(A, None, "integration_check_now", &json!({ "id": "demo_crm" })).unwrap_err().contains("switched off"));
    // Test works while off (it changes nothing).
    assert!(s.call(A, None, "integration_test", &json!({ "id": "demo_crm" })).unwrap().as_str().unwrap().contains("2 organizations"));
    assert_eq!(fake.lock().unwrap().token_seen, "tok-SECRET-1");
    s.call(A, None, "set_integration_enabled", &json!({ "id": "demo_crm", "on": true })).unwrap();
    s.tick(t0);
    assert_eq!(fake.lock().unwrap().calls, 2);
    let page = s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap();
    assert_eq!(page["card"]["state"], "connected");
    // Off again keeps every setting.
    s.call(A, None, "set_integration_enabled", &json!({ "id": "demo_crm", "on": false })).unwrap();
    let page = s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap();
    assert_eq!((page["card"]["state"].as_str(), page["fields"][0]["value"].as_str(), page["fields"][1]["set"].as_bool()), (Some("off"), Some("https://crm.example/api"), Some(true)));
    s.tick(t0 + 3600);
    assert_eq!(fake.lock().unwrap().calls, 2, "off means off");
}

#[test]
fn runs_are_logged_mapped_dry_run_and_back_off_while_failing() {
    let (s, fake) = server_with_demo();
    s.call(A, None, "save_integration", &json!({ "id": "demo_crm", "values": { "poll_minutes": "5" }, "secrets": { "api_token": "t" } })).unwrap();
    s.call(A, None, "set_integration_enabled", &json!({ "id": "demo_crm", "on": true })).unwrap();
    // A dry run reads and changes nothing.
    let dry = s.call(A, None, "integration_dry_run", &json!({ "id": "demo_crm" })).unwrap();
    assert!(dry.as_str().unwrap().contains("2 organizations, 2 new here"), "{dry}");
    assert!(s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap()["mappings"].as_array().unwrap().is_empty());
    let t0 = now();
    s.tick(t0);
    // Orgs mapped to clients.
    let page = s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap();
    assert_eq!(page["mappings"].as_array().unwrap().len(), 2);
    let client = page["clients"][0]["id"].as_i64().unwrap();
    s.call(A, None, "set_integration_mapping", &json!({ "id": "demo_crm", "outsideId": "o1", "clientId": client })).unwrap();
    assert!(s.call(A, None, "integration_check_now", &json!({ "id": "demo_crm" })).unwrap().as_str().unwrap().contains("1 with a client"));
    // Down: the schedule backs off (5 minutes, then 10, then 20).
    fake.lock().unwrap().down = true;
    let calls = || fake.lock().unwrap().calls;
    let t1 = now() + 300;
    s.tick(t1);
    let n = calls();
    s.tick(t1 + 300);
    assert_eq!(calls(), n, "one failure: the interval doubles to 10 minutes from the last try");
    s.tick(t1 + 600);
    assert_eq!(calls(), n + 1);
    let n = calls();
    s.tick(t1 + 600 + 600);
    assert_eq!(calls(), n, "two failures: 20 minutes");
    s.tick(t1 + 600 + 1200);
    assert_eq!(calls(), n + 1);
    // Failing shows on the catalogue and the dashboard, for those who may view it.
    let cat = catalogue(&s, A, json!({ "filter": "failing" }));
    let c = card(&cat, "demo_crm").unwrap();
    assert!(c["sentence"].as_str().unwrap().contains("(503)") && c["sentence"].as_str().unwrap().contains("last success:"), "{c}");
    assert_eq!(cat["failing"], 1);
    let dash = s.call(M, None, "dashboard_integrations", &json!({})).unwrap();
    assert_eq!(dash.as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect::<Vec<_>>(), vec!["demo_crm"]);
    assert!(s.call(T, None, "dashboard_integrations", &json!({})).unwrap().as_array().unwrap().is_empty(), "not for a technician");
    // The run log names each kind and who ran it.
    let page = s.call(A, None, "integration", &json!({ "id": "demo_crm" })).unwrap();
    let kinds: Vec<&str> = page["runs"].as_array().unwrap().iter().map(|r| r["kind"].as_str().unwrap()).collect();
    assert!(kinds.contains(&"dry_run") && kinds.contains(&"check") && kinds.contains(&"schedule"), "{kinds:?}");
    assert!(page["runs"].as_array().unwrap().iter().any(|r| r["kind"] == "check" && r["by"] == "Avery Tech"));
    // Back up: Check now succeeds and the failure count resets.
    fake.lock().unwrap().down = false;
    assert!(s.call(A, None, "integration_check_now", &json!({ "id": "demo_crm" })).is_ok());
    assert_eq!(catalogue(&s, A, json!({}))["failing"], 0);
}

#[test]
fn the_first_three_keep_who_may_do_what() {
    let (s, _) = server_with_demo();
    // Manager: looks at Level, Action1 and the mailbox, changes nothing (as with Settings: view).
    for c in ["level_settings", "action1_settings", "intake_settings"] {
        assert!(s.call(M, None, c, &json!({})).is_ok(), "Manager {c}");
        assert!(s.call(F, None, c, &json!({})).is_err(), "Finance {c}");
    }
    assert!(s.call(M, None, "level_check_now", &json!({})).unwrap_err().contains("Level: Change settings"));
    assert!(s.call(M, None, "save_intake_settings", &json!({ "settings": IntakeSettings::default(), "password": null })).unwrap_err().contains("Email intake: Change settings"));
    // Admin's Test is logged as a run of that connector.
    let _ = s.call(A, None, "level_test", &json!({}));
    let page = s.call(A, None, "integration", &json!({ "id": "level" })).unwrap();
    assert_eq!(page["runs"][0]["kind"], "test");
    assert!(page["card"]["sentence"].as_str().unwrap().starts_with("Not set up yet"));
}
