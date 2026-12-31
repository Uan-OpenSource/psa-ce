//! Integrations (#70): one connector framework for every outside service. Each connector
//! registers itself here (id, name, category, description, settings fields and which are secret,
//! test, check now, dry run, schedule, status) and gets the shared plumbing for free: secrets kept
//! on the server and masked, the poll schedule with backoff, the last success and the failure
//! sentence, a run log kept 90 days, a mapping of the outside service's orgs or groups to
//! clients, an on/off switch that keeps its settings, and its own three permissions (view,
//! change settings, run now) that the roles grid lists automatically.
//!
//! Adding a connector touches only its own module plus one line in `builtin()`: no edits to the
//! Settings screen, the roles grid or the dashboard, which all draw from the registry. How to
//! write one: docs/integrations.md.

use super::*;
use psa_store::IntegrationMapping;
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod action1;
pub(crate) mod create_client;
pub(crate) use create_client::*;
pub(crate) mod intake;
pub(crate) mod level;
pub(crate) mod stripe;
pub mod level_hook;
mod adapters;

#[cfg(test)]
mod tests_framework;
#[cfg(test)]
mod tests_http;

/// One outside org or group on a connector's page, with the client it goes to.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub(crate) struct IntegrationMapRow {
    pub(crate) outside_id: String,
    pub(crate) outside_name: String,
    pub(crate) client_id: Option<Id>,
    /// "12 devices; goes to Acme (from the group above)".
    pub(crate) detail: String,
    /// The group above it, for connectors whose groups nest (#88).
    pub(crate) parent_id: Option<String>,
}

/// What every connector is. Only `info`, `test` and `check` must be written; the rest has the
/// framework's own storage behind it (a connector that came before the framework, such as Level,
/// keeps its own tables by overriding them).
pub(crate) trait Connector: Send + Sync {
    fn info(&self) -> ConnectorInfo;

    /// Tries the connection without changing anything here; a sentence either way.
    fn test(&self, srv: &Server) -> R<String>;

    /// One check (the schedule and Check now): reads the service and does what it is for.
    fn check(&self, srv: &Server, now: Ts) -> R<String>;

    /// Reads the service and says what a check would do, changing nothing.
    fn dry_run(&self, _srv: &Server, _now: Ts) -> R<String> {
        Err(format!("{} has no dry run; Test checks the connection without changing anything.", self.info().name))
    }

    /// Saved values (secrets left out) and which secrets are set.
    fn values(&self, srv: &Server) -> R<(BTreeMap<String, String>, BTreeSet<String>)> {
        let info = self.info();
        let (mut v, s) = lk(&srv.desk).integration_values(info.id)?;
        for f in info.fields.iter().filter(|f| !f.secret()) {
            v.entry(f.key.clone()).or_insert_with(|| f.default.clone());
        }
        Ok((v, s))
    }

    /// Saves the page: values checked by their fields, secrets None kept, "" cleared.
    fn save(&self, srv: &Server, values: &BTreeMap<String, String>, secrets: &BTreeMap<String, Option<String>>) -> R<()> {
        let info = self.info();
        let (clean, sec) = checked_values(&info, values, secrets)?;
        lk(&srv.desk).set_integration_values(info.id, &clean, &sec)
    }

    /// Set up: every required field and secret has a value.
    fn configured(&self, srv: &Server) -> R<bool> {
        let (v, s) = self.values(srv)?;
        Ok(self.info().fields.iter().filter(|f| f.required).all(|f| if f.secret() { s.contains(&f.key) } else { v.get(&f.key).is_some_and(|x| !x.trim().is_empty()) }))
    }

    /// The last run and failures in a row.
    fn status(&self, srv: &Server) -> R<(IntegrationStatus, i64)> {
        lk(&srv.desk).integration_status(self.info().id)
    }

    fn enabled(&self, srv: &Server) -> R<bool> {
        Ok(lk(&srv.desk).integration_enabled(self.info().id)?.unwrap_or(self.info().on_by_default))
    }

    fn set_enabled(&self, srv: &Server, on: bool) -> R<()> {
        lk(&srv.desk).set_integration_enabled(self.info().id, on)
    }

    /// Something asked for a check before the interval is up (a webhook named an unknown device).
    fn wants_run_soon(&self, _srv: &Server) -> bool {
        false
    }

    fn mappings(&self, srv: &Server) -> R<Vec<IntegrationMapRow>> {
        Ok(lk(&srv.desk)
            .integration_mappings(self.info().id)?
            .into_iter()
            .map(|m: IntegrationMapping| IntegrationMapRow { outside_id: m.outside_id, outside_name: m.outside_name, client_id: m.client_id, detail: String::new(), parent_id: None })
            .collect())
    }

    /// Gives an outside group to a client (or none), on a desk the caller already holds.
    fn set_mapping_in(&self, d: &mut Desk, outside_id: &str, client: Option<Id>) -> R<()> {
        d.set_integration_mapping(self.info().id, outside_id, client)
    }

    fn set_mapping(&self, srv: &Server, outside_id: &str, client: Option<Id>) -> R<()> {
        self.set_mapping_in(&mut lk(&srv.desk), outside_id, client)
    }

    /// Whether a group without a client of its own already goes with the group above it (Level's
    /// tree does); then a child that follows its parent needs no mapping of its own (#88).
    fn children_inherit(&self) -> bool {
        false
    }

    /// Extra sentences for its page (whether a webhook receiver listens, and so on).
    fn notes(&self, _srv: &Server) -> Vec<String> {
        vec![]
    }
}

/// Every connector built in: one line each.
pub(crate) fn builtin() -> Vec<Arc<dyn Connector>> {
    vec![Arc::new(adapters::Level), Arc::new(adapters::Action1), Arc::new(adapters::Intake), Arc::new(stripe::Stripe)]
}

/// The page's values checked against the fields: unknown keys refused, numbers and addresses
/// checked; secrets only for secret fields.
pub(crate) fn checked_values(info: &ConnectorInfo, values: &BTreeMap<String, String>, secrets: &BTreeMap<String, Option<String>>) -> R<(BTreeMap<String, String>, BTreeMap<String, Option<String>>)> {
    let mut clean = BTreeMap::new();
    for (k, v) in values {
        let f = info.fields.iter().find(|f| &f.key == k && !f.secret()).ok_or_else(|| format!("internal error: {} has no setting {k}", info.name))?;
        clean.insert(k.clone(), f.check(v)?);
    }
    let mut sec = BTreeMap::new();
    for (k, v) in secrets {
        info.fields.iter().find(|f| &f.key == k && f.secret()).ok_or_else(|| format!("internal error: {} has no secret {k}", info.name))?;
        sec.insert(k.clone(), v.as_ref().map(|x| x.trim().to_string()));
    }
    Ok((clean, sec))
}

/// The minutes between scheduled runs, from the connector's interval field.
fn interval_of(c: &dyn Connector, srv: &Server) -> Option<i64> {
    let info = c.info();
    let key = info.interval_field.clone()?;
    let v = c.values(srv).ok()?.0;
    Some(v.get(&key).and_then(|x| x.trim().parse().ok()).unwrap_or(info.interval_default))
}

impl Server {
    /// The connector with this id, or a sentence.
    pub(crate) fn connector(&self, id: &str) -> R<Arc<dyn Connector>> {
        self.registry.iter().find(|c| c.info().id == id).cloned().ok_or_else(|| format!("There is no integration called {id}."))
    }

    /// Registers the connectors: their names for permission labels, and their permissions handed
    /// out once (view to roles that may look at settings, change and run to those that may change
    /// them), so a connector added later starts with the same people as the others.
    pub(crate) fn register_connectors(&self) {
        let t = now();
        for c in &self.registry {
            let info = c.info();
            set_connector_label(info.id, &info.name);
            let _ = lk(&self.desk).grant_integration_once(info.id, t);
        }
    }

    /// The schedule's part: every switched-on, set-up connector whose (backed-off) interval has
    /// passed, or that asked for a run soon. A switched-off connector never runs.
    pub(crate) fn integrations_tick(&self, now: Ts) {
        for c in self.registry.clone() {
            let Some(interval) = interval_of(c.as_ref(), self) else { continue };
            if !c.enabled(self).unwrap_or(false) || !c.configured(self).unwrap_or(false) {
                continue;
            }
            let (st, failures) = c.status(self).unwrap_or_default();
            if c.wants_run_soon(self) || integration_due(st.last_try_at, interval, failures, now) {
                let _ = self.integration_run(c.as_ref(), RunKind::Schedule, now, None);
            }
        }
    }

    /// One run of any kind, timed and written to the run log (a scheduled run or Check now also
    /// moves the failure count the backoff reads). Refused while switched off, except Test.
    pub(crate) fn integration_run(&self, c: &dyn Connector, kind: RunKind, now: Ts, by: Option<Id>) -> R<String> {
        let info = c.info();
        if kind != RunKind::Test && !c.enabled(self)? {
            return Err(format!("{} is switched off, so it does not run. Switch it on first.", info.name));
        }
        let started = Instant::now();
        let r = match kind {
            RunKind::Test => c.test(self),
            RunKind::DryRun => c.dry_run(self, now),
            RunKind::Schedule | RunKind::Check => c.check(self, now),
        };
        let ms = started.elapsed().as_millis() as i64;
        let _ = lk(&self.desk).integration_record(info.id, kind, &r, now, ms, by);
        r
    }

    /// A connector's card: its state and the sentence behind it.
    fn integration_card(&self, c: &dyn Connector, a: &Access, t: Ts) -> R<IntegrationCard> {
        let info = c.info();
        let (st, _) = c.status(self)?;
        let enabled = c.enabled(self)?;
        let configured = c.configured(self)?;
        let state = IntegrationState::of(enabled, configured, !st.last_error.is_empty());
        let sentence = match state {
            IntegrationState::NotSetUp => format!("Not set up yet. {}", info.description),
            IntegrationState::Off => "Switched off: it does not run, and its settings are kept.".into(),
            _ => st.sentence(&|x| short_local(x, t)),
        };
        Ok(IntegrationCard {
            id: info.id.into(),
            name: info.name.clone(),
            category: info.category,
            category_label: info.category.label().into(),
            description: info.description.clone(),
            state,
            state_label: state.label().into(),
            sentence,
            last_success: st.last_success_at.map(|x| short_local(x, t)).unwrap_or_default(),
            enabled,
            can_change: a.can(Permission::Integration(info.id, IntegrationVerb::Change)),
            can_run: a.can(Permission::Integration(info.id, IntegrationVerb::Run)),
            dry_run: info.dry_run,
            scheduled: info.interval_field.is_some(),
        })
    }
}

// ------------------------------------------------------------ what the screens see

#[derive(Serialize, Clone, Debug)]
pub(crate) struct IntegrationCard {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) category: IntegrationCategory,
    pub(crate) category_label: String,
    pub(crate) description: String,
    pub(crate) state: IntegrationState,
    pub(crate) state_label: String,
    /// What happened last and when it last worked, in a sentence.
    pub(crate) sentence: String,
    pub(crate) last_success: String,
    pub(crate) enabled: bool,
    pub(crate) can_change: bool,
    pub(crate) can_run: bool,
    pub(crate) dry_run: bool,
    /// Runs on the server's schedule (Check now applies).
    pub(crate) scheduled: bool,
}

#[derive(Serialize)]
pub(crate) struct CategoryCount {
    key: IntegrationCategory,
    label: String,
    count: i64,
}

/// The catalogue: the cards that match, connected and failing first, and counts for the filters.
#[derive(Serialize)]
pub(crate) struct IntegrationCatalogue {
    cards: Vec<IntegrationCard>,
    /// Every connector the person may see, by state (for the filter chips).
    connected: i64,
    failing: i64,
    available: i64,
    total: i64,
    categories: Vec<CategoryCount>,
}

#[derive(Serialize, Clone, Debug)]
pub(crate) struct ChoiceKv {
    pub(crate) value: String,
    pub(crate) label: String,
}

/// One field of a connector's page. A secret's value is never sent: only whether it is set.
#[derive(Serialize, Clone, Debug)]
pub(crate) struct IntegrationFieldView {
    key: String,
    label: String,
    /// "text", "url", "secret", "number", "bool" or "choice".
    kind: String,
    hint: String,
    required: bool,
    min: Option<i64>,
    max: Option<i64>,
    choices: Vec<ChoiceKv>,
    value: String,
    set: bool,
}

#[derive(Serialize, Clone, Debug)]
pub(crate) struct IntegrationRunView {
    at: String,
    kind: RunKind,
    kind_label: String,
    ok: bool,
    sentence: String,
    by: String,
    ms: i64,
}

/// A connector's settings page, drawn from its registry entry.
#[derive(Serialize)]
pub(crate) struct IntegrationPage {
    card: IntegrationCard,
    fields: Vec<IntegrationFieldView>,
    /// What the outside service's org or group is called; None: no mapping table.
    mapping_label: Option<String>,
    mappings: Vec<IntegrationMapRow>,
    clients: Vec<level::ClientPick>,
    notes: Vec<String>,
    runs: Vec<IntegrationRunView>,
}

// ------------------------------------------------------------ commands

/// The catalogue (only connectors the person may view).
pub(crate) fn integrations(s: &Ctx, text: Option<String>, filter: Option<IntegrationFilter>, category: Option<IntegrationCategory>) -> R<IntegrationCatalogue> {
    let a = s.access()?;
    let t = now();
    let mut all = vec![];
    for c in s.srv.registry.iter() {
        if a.can(Permission::Integration(c.info().id, IntegrationVerb::View)) {
            all.push(s.srv.integration_card(c.as_ref(), &a, t)?);
        }
    }
    let count = |f: IntegrationFilter| all.iter().filter(|c| f.keeps(c.state)).count() as i64;
    let (connected, failing, available, total) = (count(IntegrationFilter::Connected), count(IntegrationFilter::Failing), count(IntegrationFilter::Available), all.len() as i64);
    let categories = IntegrationCategory::ALL
        .iter()
        .map(|k| CategoryCount { key: *k, label: k.label().into(), count: all.iter().filter(|c| c.category == *k).count() as i64 })
        .filter(|c| c.count > 0)
        .collect();
    let text = text.unwrap_or_default();
    let filter = filter.unwrap_or_default();
    let mut cards: Vec<IntegrationCard> =
        all.into_iter().filter(|c| filter.keeps(c.state) && category.is_none_or(|k| c.category == k) && integration_matches(&text, &c.name, c.category, &c.description)).collect();
    cards.sort_by(|x, y| x.state.rank().cmp(&y.state.rank()).then_with(|| x.name.to_lowercase().cmp(&y.name.to_lowercase())));
    Ok(IntegrationCatalogue { cards, connected, failing, available, total, categories })
}

/// One connector's page (the guard checked its view permission).
pub(crate) fn integration(s: &Ctx, id: String) -> R<IntegrationPage> {
    let a = s.access()?;
    let t = now();
    let c = s.srv.connector(&id)?;
    let info = c.info();
    let card = s.srv.integration_card(c.as_ref(), &a, t)?;
    let (values, secrets) = c.values(s.srv)?;
    let fields = info
        .fields
        .iter()
        .map(|f| {
            let (kind, min, max, choices) = match &f.kind {
                FieldKind::Text => ("text", None, None, vec![]),
                FieldKind::Url => ("url", None, None, vec![]),
                FieldKind::Secret => ("secret", None, None, vec![]),
                FieldKind::Number { min, max } => ("number", Some(*min), Some(*max), vec![]),
                FieldKind::Bool => ("bool", None, None, vec![]),
                FieldKind::Choice { choices } => ("choice", None, None, choices.iter().map(|(v, l)| ChoiceKv { value: v.clone(), label: l.clone() }).collect()),
            };
            IntegrationFieldView {
                key: f.key.clone(),
                label: f.label.clone(),
                kind: kind.into(),
                hint: f.hint.clone(),
                required: f.required,
                min,
                max,
                choices,
                value: if f.secret() { String::new() } else { values.get(&f.key).cloned().unwrap_or_else(|| f.default.clone()) },
                set: if f.secret() { secrets.contains(&f.key) } else { values.get(&f.key).is_some_and(|v| !v.is_empty()) },
            }
        })
        .collect();
    let mappings = if info.mapping.is_some() { c.mappings(s.srv)? } else { vec![] };
    let d = s.desk()?;
    let clients = if info.mapping.is_some() { d.list_clients("")?.into_iter().map(|c| level::ClientPick { id: c.id, name: c.name }).collect() } else { vec![] };
    let runs = d
        .integration_runs(info.id, 50)?
        .into_iter()
        .map(|r| IntegrationRunView { at: short_local(r.at, t), kind: r.kind, kind_label: r.kind.label().into(), ok: r.ok, sentence: r.sentence, by: r.by.unwrap_or_else(|| "the server".into()), ms: r.ms })
        .collect();
    drop(d);
    Ok(IntegrationPage { card, fields, mapping_label: info.mapping.clone(), mappings, clients, notes: c.notes(s.srv), runs })
}

pub(crate) fn save_integration(s: &Ctx, id: String, values: BTreeMap<String, String>, secrets: BTreeMap<String, Option<String>>) -> R<()> {
    s.srv.connector(&id)?.save(s.srv, &values, &secrets)
}

/// The switch: off keeps every setting and stops every run.
pub(crate) fn set_integration_enabled(s: &Ctx, id: String, on: bool) -> R<()> {
    s.srv.connector(&id)?.set_enabled(s.srv, on)
}

pub(crate) fn set_integration_mapping(s: &Ctx, id: String, outside_id: String, client_id: Option<Id>) -> R<()> {
    let c = s.srv.connector(&id)?;
    if c.info().mapping.is_none() {
        return Err(format!("{} does not map anything to clients.", c.info().name));
    }
    c.set_mapping(s.srv, &outside_id, client_id)
}

pub(crate) fn integration_test(s: &Ctx, id: String) -> R<String> {
    let c = s.srv.connector(&id)?;
    s.srv.integration_run(c.as_ref(), RunKind::Test, now(), s.me()?)
}

pub(crate) fn integration_check_now(s: &Ctx, id: String) -> R<String> {
    let c = s.srv.connector(&id)?;
    s.srv.integration_run(c.as_ref(), RunKind::Check, now(), s.me()?)
}

pub(crate) fn integration_dry_run(s: &Ctx, id: String) -> R<String> {
    let c = s.srv.connector(&id)?;
    s.srv.integration_run(c.as_ref(), RunKind::DryRun, now(), s.me()?)
}

/// Failing connectors for the dashboard: only those the person may view.
pub(crate) fn dashboard_integrations(s: &Ctx) -> R<Vec<IntegrationCard>> {
    let a = s.access()?;
    let t = now();
    let mut out = vec![];
    for c in s.srv.registry.iter() {
        if a.can(Permission::Integration(c.info().id, IntegrationVerb::View)) {
            let card = s.srv.integration_card(c.as_ref(), &a, t)?;
            if card.state == IntegrationState::Failing {
                out.push(card);
            }
        }
    }
    Ok(out)
}

/// The roles grid's rows for the registered connectors.
pub(crate) fn integration_perm_rows(srv: &Server) -> Vec<IntegrationPermRow> {
    srv.registry
        .iter()
        .map(|c| {
            let info = c.info();
            IntegrationPermRow {
                key: info.id.into(),
                label: info.name.clone(),
                hint: info.description.clone(),
                cells: IntegrationVerb::ALL.iter().map(|v| Permission::Integration(info.id, *v).key()).collect(),
            }
        })
        .collect()
}
