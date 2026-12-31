//! The reads (#131), once, for both the command line and the MCP server: what each takes, which
//! server commands it asks, and the part of the answer worth an agent's attention. The screens'
//! answers carry a lot an agent has no use for (colours, picker choices, the same thing twice),
//! so each read keeps the fields named here; `read` gives any open command's whole answer.
//!
//! Nothing here protects anything: the server decides what an agent may read (`psa_server::guard`).

use psa_server::guard::AGENT_READS;
use serde_json::{json, Map, Value};

pub type R<T> = Result<T, String>;

/// Whoever answers a server command (the connection; a stand-in in tests).
pub trait Ask {
    fn ask(&self, cmd: &str, args: Value) -> R<Value>;
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Text,
    Number,
    Flag,
    /// A JSON object.
    Json,
}

pub struct Param {
    pub name: &'static str,
    pub kind: Kind,
    pub required: bool,
    pub help: &'static str,
    /// The only values taken, if there is a fixed list.
    pub one_of: &'static [&'static str],
}

pub struct Op {
    pub name: &'static str,
    pub help: &'static str,
    /// The required ones first: on the command line they may be given in this order, unnamed.
    pub params: &'static [Param],
}

const fn p(name: &'static str, kind: Kind, required: bool, help: &'static str) -> Param {
    Param { name, kind, required, help, one_of: &[] }
}
const fn choice(name: &'static str, required: bool, help: &'static str, one_of: &'static [&'static str]) -> Param {
    Param { name, kind: Kind::Text, required, help, one_of }
}

const CLIENT: &str = "The client's name (or enough of it to be the only one), or its id.";
const TICKET_SETS: &[&str] = &["breached", "at_risk", "due_soon", "new_unassigned", "waiting_on_us", "stale", "uncharged", "due_today", "opened_today", "closed_today", "updated_today"];

pub const OPS: &[Op] = &[
    Op { name: "overview", help: "The company at a glance: tickets late or at risk, what waits on us, money owed, unbilled time, monthly recurring revenue. Only what this agent's role may see.", params: &[] },
    Op { name: "search", help: "Find tickets, clients, contacts, invoices, quotes and assets by words.", params: &[p("text", Kind::Text, true, "What to look for.")] },
    Op {
        name: "tickets",
        help: "List tickets, most urgent first. Without a status only active ones are listed (not resolved or closed).",
        params: &[
            p("client", Kind::Text, false, CLIENT),
            p("status", Kind::Text, false, "A status by name, such as Open, or \"all\"."),
            choice("which", false, "Only these. breached: an SLA deadline has passed. stale: no change for some days.", TICKET_SETS),
            p("unassigned", Kind::Flag, false, "Only tickets nobody has."),
            p("text", Kind::Text, false, "Words in the title or the client's name."),
            p("limit", Kind::Number, false, "How many at most (25 unless given, 200 at most)."),
            p("offset", Kind::Number, false, "Skip this many, for the next page."),
        ],
    },
    Op { name: "ticket", help: "One ticket with its whole history: notes, emails, time, charges, SLA.", params: &[p("ticket", Kind::Text, true, "The ticket's number, such as 1042 or T-001042.")] },
    Op { name: "clients", help: "List clients, or those whose name has these words.", params: &[p("text", Kind::Text, false, "Part of the name.")] },
    Op { name: "client", help: "One client: contacts, locations, notes, contracts, open tickets, money owed and what happened lately.", params: &[p("client", Kind::Text, true, CLIENT)] },
    Op { name: "contracts", help: "List contracts, or one client's.", params: &[p("client", Kind::Text, false, CLIENT)] },
    Op { name: "contract", help: "One contract with its lines and rates.", params: &[p("id", Kind::Number, true, "The contract's id, from contracts.")] },
    Op {
        name: "invoices",
        help: "List invoices.",
        params: &[p("client", Kind::Text, false, CLIENT), choice("which", false, "Only these. paid30: paid in the last 30 days.", &["draft", "open", "overdue", "paid30"])],
    },
    Op { name: "invoice", help: "One invoice with its lines.", params: &[p("invoice", Kind::Text, true, "Its number, such as INV-00042, or \"id:7\" for a draft, which has no number yet.")] },
    Op { name: "owed", help: "What each client owes, by how late it is.", params: &[] },
    Op { name: "unbilled", help: "A client's time not on an invoice yet, and which contract line covers it.", params: &[p("client", Kind::Text, true, CLIENT)] },
    Op {
        name: "assets",
        help: "List assets (computers, servers, network devices).",
        params: &[
            p("client", Kind::Text, false, CLIENT),
            p("text", Kind::Text, false, "Name, serial number, hostname, or any field's value."),
            p("limit", Kind::Number, false, "How many at most (25 unless given, 200 at most)."),
            p("offset", Kind::Number, false, "Skip this many, for the next page."),
        ],
    },
    Op { name: "asset", help: "One asset with its fields.", params: &[p("id", Kind::Number, true, "The asset's id, from assets.")] },
    Op { name: "quotes", help: "List quotes, or one client's.", params: &[p("client", Kind::Text, false, CLIENT)] },
    Op { name: "projects", help: "List projects, or one client's.", params: &[p("client", Kind::Text, false, CLIENT), p("closed", Kind::Flag, false, "Closed ones too.")] },
    Op {
        name: "report",
        help: "A report's figures and tables for a range of days.",
        params: &[
            choice("kind", true, "Which report.", &["tickets", "sla", "utilisation", "revenue", "satisfaction", "assignments", "profit"]),
            p("from", Kind::Text, true, "First day, as 2026-12-01."),
            p("to", Kind::Text, true, "Last day, as 2026-12-31."),
        ],
    },
    Op {
        name: "read",
        help: "Any other read by the server's own command name, with its whole answer. Without a command, the names open to agents. Prefer the other reads: they are shorter.",
        params: &[p("command", Kind::Text, false, "The command, such as recurring_tickets."), p("args", Kind::Json, false, "Its arguments, such as {\"clientId\": 3}.")],
    },
];

pub fn op(name: &str) -> Option<&'static Op> {
    OPS.iter().find(|o| o.name == name)
}

/// The arguments given, checked against what the read takes, so a misspelt one is refused and
/// not quietly left out (which would answer a different question).
pub struct Args(Map<String, Value>);

impl Args {
    pub fn check(op: &Op, given: Map<String, Value>) -> R<Args> {
        let mut out = Map::new();
        for (k, v) in given {
            if v.is_null() {
                continue;
            }
            let Some(q) = op.params.iter().find(|q| q.name == k) else {
                let names: Vec<&str> = op.params.iter().map(|q| q.name).collect();
                return Err(if names.is_empty() { format!("{} takes nothing, not {k}.", op.name) } else { format!("{} does not take {k}. It takes: {}.", op.name, names.join(", ")) });
            };
            let ok = match q.kind {
                Kind::Text => match v {
                    Value::String(s) => Some(Value::String(s.trim().to_string())),
                    // A model may well send a ticket number as a number.
                    Value::Number(n) => Some(Value::String(n.to_string())),
                    _ => None,
                },
                Kind::Number => match &v {
                    Value::Number(n) => n.as_i64().map(Value::from),
                    Value::String(s) => s.trim().parse::<i64>().ok().map(Value::from),
                    _ => None,
                },
                Kind::Flag => v.is_boolean().then_some(v),
                Kind::Json => match v {
                    Value::Object(_) => Some(v),
                    Value::String(s) => serde_json::from_str(&s).ok().filter(Value::is_object),
                    _ => None,
                },
            };
            let want = match q.kind {
                Kind::Text => "words",
                Kind::Number => "a whole number",
                Kind::Flag => "true or false",
                Kind::Json => "a JSON object",
            };
            let v = ok.ok_or_else(|| format!("{k} should be {want}."))?;
            if let (false, Some(s)) = (q.one_of.is_empty(), v.as_str()) {
                if !q.one_of.contains(&s) {
                    return Err(format!("{k} should be one of: {}.", q.one_of.join(", ")));
                }
            }
            out.insert(k, v);
        }
        for q in op.params.iter().filter(|q| q.required) {
            if out.get(q.name).is_none_or(|v| v.as_str() == Some("")) {
                return Err(format!("{} needs {}: {}", op.name, q.name, q.help));
            }
        }
        Ok(Args(out))
    }
    fn text(&self, k: &str) -> Option<&str> {
        self.0.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
    }
    fn num(&self, k: &str) -> Option<i64> {
        self.0.get(k).and_then(Value::as_i64)
    }
    fn flag(&self, k: &str) -> bool {
        self.0.get(k).and_then(Value::as_bool).unwrap_or(false)
    }
    fn page(&self) -> (i64, i64) {
        (self.num("limit").unwrap_or(25).clamp(1, 200), self.num("offset").unwrap_or(0).max(0))
    }
}

// ---- finding things by the names people use

fn client_id(a: &dyn Ask, who: &str) -> R<i64> {
    let all = a.ask("list_clients", json!({ "text": "" }))?;
    let all = all.as_array().cloned().unwrap_or_default();
    let name = |c: &Value| c["name"].as_str().unwrap_or("").to_string();
    let want = who.to_lowercase();
    if let Some(c) = all.iter().find(|c| name(c).to_lowercase() == want) {
        return Ok(c["id"].as_i64().unwrap_or(0));
    }
    if let Ok(id) = who.parse::<i64>() {
        return if all.iter().any(|c| c["id"] == id) { Ok(id) } else { Err(format!("There is no client with id {id}.")) };
    }
    let hits: Vec<&Value> = all.iter().filter(|c| name(c).to_lowercase().contains(&want)).collect();
    match hits.as_slice() {
        [c] => Ok(c["id"].as_i64().unwrap_or(0)),
        [] => Err(format!("No client's name has \"{who}\" in it.")),
        _ => {
            let names: Vec<String> = hits.iter().take(10).map(|c| name(c)).collect();
            Err(format!("{} clients match \"{who}\": {}{}. Say which.", hits.len(), names.join(", "), if hits.len() > 10 { ", ..." } else { "" }))
        }
    }
}

fn client_arg(a: &dyn Ask, args: &Args) -> R<Option<i64>> {
    args.text("client").map(|c| client_id(a, c)).transpose()
}

/// The number in a reference: 42 for "T-000042", "#42" and "42".
fn number_in(text: &str) -> Option<i64> {
    let digits: String = text.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse().ok()
}

fn ticket_query(client: Option<i64>, text: &str) -> Value {
    json!({ "status_ids": [], "client_id": client, "assignee": "anyone", "text": text, "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null, "team": "any" })
}

fn ticket_id(a: &dyn Ask, which: &str) -> R<i64> {
    let missing = || format!("There is no ticket {which}.");
    let n = number_in(which).ok_or_else(missing)?;
    // The queue finds a number in any form and any status; its title search may bring others too.
    let r = a.ask("list_tickets", json!({ "query": ticket_query(None, &n.to_string()), "sort": { "column": "number", "descending": false }, "offset": 0, "limit": 1000 }))?;
    let row = r["rows"].as_array().and_then(|v| v.iter().find(|t| t["reference"].as_str().and_then(number_in) == Some(n)));
    row.and_then(|t| t["id"].as_i64()).ok_or_else(missing)
}

fn invoice_id(a: &dyn Ask, which: &str) -> R<i64> {
    if let Some(id) = which.strip_prefix("id:") {
        return id.trim().parse().map_err(|_| "After id: comes the invoice's id, a number.".to_string());
    }
    let all = a.ask("invoices", json!({ "clientId": null, "state": null, "set": null }))?;
    let all = all.as_array().cloned().unwrap_or_default();
    let num = |v: &Value| v["summary"]["number"].as_str().unwrap_or("").to_string();
    let hit = all.iter().find(|v| num(v).eq_ignore_ascii_case(which)).or_else(|| {
        let n = which.parse::<i64>().ok()?;
        all.iter().find(|v| number_in(&num(v)) == Some(n))
    });
    hit.and_then(|v| v["summary"]["id"].as_i64()).ok_or_else(|| format!("There is no invoice {which}. A draft has no number: use id:, from invoices."))
}

// ---- keeping what matters

/// Nothing to say: left out of an answer.
fn blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

fn at<'a>(v: &'a Value, path: &str) -> &'a Value {
    path.split('.').fold(v, |v, k| &v[k])
}

/// These fields, in this order, under their new names: "name=path.in.the.answer" or just "name".
fn keep(v: &Value, fields: &str) -> Value {
    let mut out = Map::new();
    for f in fields.split_whitespace() {
        let (name, path) = f.split_once('=').unwrap_or((f, f));
        let x = at(v, path);
        if !blank(x) {
            out.insert(name.to_string(), x.clone());
        }
    }
    Value::Object(out)
}

fn rows(v: &Value, fields: &str) -> Value {
    Value::Array(v.as_array().map(|a| a.iter().map(|x| keep(x, fields)).collect()).unwrap_or_default())
}

fn with(mut v: Value, more: Vec<(&str, Value)>) -> Value {
    for (k, x) in more {
        if !blank(&x) {
            v[k] = x;
        }
    }
    v
}

/// A page of a longer list says so, so nobody takes it for the whole.
fn page(list: &str, r: &Value, fields: &str, offset: i64) -> Value {
    let got = rows(&r["rows"], fields);
    let (n, total) = (got.as_array().map_or(0, |a| a.len()) as i64, r["total"].as_i64().unwrap_or(0));
    let mut out = json!({ "total": total });
    if offset + n < total {
        out["more"] = json!(format!("{} more: ask again with offset {}", total - offset - n, offset + n));
    }
    out[list] = got;
    out
}

pub fn run(a: &dyn Ask, name: &str, given: Map<String, Value>) -> R<Value> {
    let o = op(name).ok_or_else(|| format!("There is no read called {name}."))?;
    let x = Args::check(o, given)?;
    match name {
        "overview" => {
            let d = a.ask("dashboard", Value::Null)?;
            let h = &d["health"];
            let tickets = with(
                keep(h, "sla_breached=breached sla_at_risk=at_risk waiting_on_us stale=ops.stale stale_days=ops.stale_days active=ops.active_tickets opened_today=ops.opened_today closed_today=ops.closed_today sla_met_30_days=met_text average_first_response=ops.avg_first_response average_resolve=ops.avg_resolve with_uncharged_time=uncharged"),
                vec![("longest_waiting_on_us", rows(&h["waiting_top"], "ticket=reference title client age sla"))],
            );
            let money = keep(&d["money"], "owed=owed.total overdue overdue_invoices drafts drafts_total unbilled_hours unbilled_amount monthly_recurring=mrr contracts=mrr_contracts paid_this_month=paid_month renewals");
            Ok(with(json!({}), vec![("tickets", if h.is_null() { Value::Null } else { tickets }), ("money", money)]))
        }
        "search" => {
            let r = a.ask("search", json!({ "text": x.text("text") }))?;
            Ok(json!({ "found": r }))
        }
        "tickets" => {
            let client = client_arg(a, &x)?;
            let mut q = ticket_query(client, x.text("text").unwrap_or(""));
            if let Some(want) = x.text("status") {
                let w = a.ask("workflow", Value::Null)?;
                let all = w["statuses"].as_array().cloned().unwrap_or_default();
                let ids: Vec<Value> = all.iter().filter(|s| want.eq_ignore_ascii_case("all") || s["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(want))).map(|s| s["id"].clone()).collect();
                if ids.is_empty() {
                    let names: Vec<&str> = all.iter().filter(|s| s["retired"] != true).filter_map(|s| s["name"].as_str()).collect();
                    return Err(format!("There is no status {want}. There are: {}, or all.", names.join(", ")));
                }
                q["status_ids"] = Value::Array(ids);
            }
            if x.flag("unassigned") {
                q["assignee"] = json!("unassigned");
            }
            if let Some(s) = x.text("which") {
                q["set"] = json!(s);
            }
            let (limit, offset) = x.page();
            let r = a.ask("list_tickets", json!({ "query": q, "sort": { "column": "queue", "descending": false }, "offset": offset, "limit": limit }))?;
            Ok(page("tickets", &r, "ticket=reference title client=client_name status=status_label priority=priority_label assignee=assignee_name team board=board_name age updated sla due waiting_on=reply_short logged billing=billing_label tags", offset))
        }
        "ticket" => {
            let id = ticket_id(a, x.text("ticket").unwrap_or(""))?;
            let d = a.ask("ticket_detail", json!({ "id": id }))?;
            let v = keep(&d, "ticket=reference title=ticket.title client=client.name client_notes=client.notes contact=contact.name contact_email=contact.email contact_phone=contact.phone status=status_label priority=priority_label assignee=assignee_name team=team.name board=board.name category=category_label waiting_on=reply_label created updated due sla_policy=policy_text response=respond resolution=resolve logged billable billing=billing_label uncharged=uncharged_text tags survey");
            let charges = Value::Array(d["charges"].as_array().cloned().unwrap_or_default());
            Ok(with(v, vec![("charges", charges), ("history", rows(&d["events"], "when who kind internal title from body"))]))
        }
        "clients" => {
            let r = a.ask("list_clients", json!({ "text": x.text("text").unwrap_or("") }))?;
            Ok(json!({ "clients": r }))
        }
        "client" => {
            let id = client_id(a, x.text("client").unwrap_or(""))?;
            let c = a.ask("client_summary", json!({ "clientId": id }))?;
            let mut v = keep(&c, "id=client.id client=client.name phone=client.phone notes=client.notes");
            if c["show_tickets"] == true {
                v = with(v, vec![("open_tickets", c["open"].clone()), ("late_tickets", c["overdue"].clone())]);
            }
            if c["show_money"] == true {
                v = with(v, vec![("owed", keep(&c["owed"], "total current days_1_30 days_31_60 over_60")), ("unbilled", keep(&c, "hours=unbilled_hours amount=unbilled_amount hours_no_contract_covers=uncovered_hours"))]);
            }
            let lately = a.ask("client_timeline", json!({ "clientId": id, "limit": 15 }))?;
            Ok(with(v, vec![
                ("contacts", rows(&c["contacts"], "id name email phone")),
                ("locations", rows(&c["locations"], "name address")),
                ("contracts", c["contracts"].clone()),
                ("lately", lately["events"].clone()),
            ]))
        }
        "contracts" => {
            let r = a.ask("contracts", json!({ "clientId": client_arg(a, &x)? }))?;
            Ok(json!({ "contracts": rows(&r, "id client=client_name name state=state_label start end monthly") }))
        }
        "contract" => {
            let c = a.ask("contract", json!({ "id": x.num("id") }))?;
            let v = keep(&c, "id=contract.id client=client_name name=contract.name state=state_label start=contract.start_on end=contract.end_on monthly renewal=renewal_text");
            Ok(with(v, vec![("lines", rows(&c["lines"], "description=line.description kind=kind_label quantity=quantity_input rate=rate_input charge service=service_name work_type=work_type_name")), ("products", c["products"].clone())]))
        }
        "invoices" => {
            let r = a.ask("invoices", json!({ "clientId": client_arg(a, &x)?, "state": null, "set": x.text("which") }))?;
            Ok(json!({ "invoices": rows(&r, "id=summary.id number client=summary.client state=state_label period issued due total balance") }))
        }
        "invoice" => {
            let v = a.ask("invoice", json!({ "id": invoice_id(a, x.text("invoice").unwrap_or(""))? }))?;
            let head = keep(&v, "id=row.summary.id number=row.number client=row.summary.client state=row.state_label period=row.period issued=row.issued due=row.due terms subtotal tax_rate=tax_label tax total balance=row.balance");
            Ok(with(head, vec![("lines", rows(&v["lines"], "description=line.description quantity unit_price amount tax")), ("time", rows(&v["time"], "date ticket=reference title work_type hours amount"))]))
        }
        "owed" => {
            let r = a.ask("money_owed", Value::Null)?;
            const F: &str = "client total current days_1_30 days_31_60 over_60";
            Ok(json!({ "as_of": r["today"], "all": keep(&r["sum"], F), "clients": rows(&r["rows"], F) }))
        }
        "unbilled" => {
            let r = a.ask("unbilled", json!({ "clientId": client_id(a, x.text("client").unwrap_or(""))? }))?;
            Ok(with(keep(&r, "covered_hours covered_amount uncovered_hours"), vec![("time", rows(&r["rows"], "date ticket=time.reference title=time.title work_type hours amount bills_to"))]))
        }
        "assets" => {
            let (limit, offset) = x.page();
            let q = json!({ "text": x.text("text").unwrap_or(""), "client_id": client_arg(a, &x)?, "type_id": null, "billable": null, "source": null, "state": "active", "warranty_days": null });
            let r = a.ask("asset_list", json!({ "query": q, "sort": { "column": "default", "descending": false }, "offset": offset, "limit": limit }))?;
            Ok(page("assets", &r, "id name client type=type_name make_model serial hostname location warranty_end last_seen source=source_label", offset))
        }
        "asset" => {
            let d = a.ask("asset_detail", json!({ "id": x.num("id") }))?;
            let v = keep(&d, "id=asset.id name=asset.name type=type_name make=asset.manufacturer model=asset.model serial=asset.serial hostname=asset.hostname location warranty=warranty_text source=asset.source retired=asset.retired notes=asset.notes tickets");
            Ok(with(v, vec![("fields", rows(&d["fields"], "name value"))]))
        }
        "quotes" => {
            let r = a.ask("quotes", json!({ "clientId": client_arg(a, &x)? }))?;
            Ok(json!({ "quotes": rows(&r, "id quote=reference title client state=state_label valid_until one_off monthly") }))
        }
        "projects" => {
            let r = a.ask("projects", json!({ "clientId": client_arg(a, &x)?, "closed": x.flag("closed") }))?;
            Ok(json!({ "projects": rows(&r, "id name client status=status_label billing=billing_label manager due_on effort=effort_text") }))
        }
        "report" => {
            let r = a.ask("report", json!({ "kind": x.text("kind"), "from": x.text("from"), "to": x.text("to") }))?;
            let mut out = keep(&r, "title period notes");
            for f in r["figures"].as_array().into_iter().flatten() {
                out["figures"][f["label"].as_str().unwrap_or("?")] = f["value"].clone();
            }
            // Each table's rows by column name, its total last.
            for t in r["tables"].as_array().into_iter().flatten() {
                let cols: Vec<&str> = t["columns"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let line = |row: &Value| Value::Object(cols.iter().zip(row.as_array().into_iter().flatten()).map(|(c, v)| (c.to_string(), v.clone())).collect());
                let mut all: Vec<Value> = t["rows"].as_array().into_iter().flatten().map(line).collect();
                if !blank(&t["total"]) {
                    all.push(line(&t["total"]));
                }
                out[t["title"].as_str().unwrap_or("Table")] = Value::Array(all);
            }
            Ok(out)
        }
        "read" => match x.text("command") {
            None => Ok(json!({ "commands": AGENT_READS })),
            Some(c) => a.ask(c, x.0.get("args").cloned().unwrap_or(json!({}))),
        },
        _ => Err(format!("There is no read called {name}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Clients;
    impl Ask for Clients {
        fn ask(&self, cmd: &str, _: Value) -> R<Value> {
            assert_eq!(cmd, "list_clients");
            Ok(json!([{ "id": 3, "name": "Acme" }, { "id": 4, "name": "Acme Dental" }, { "id": 5, "name": "Birch Law" }]))
        }
    }

    #[test]
    fn a_client_is_found_by_name_part_or_id_and_two_matches_are_not_guessed_at() {
        assert_eq!(client_id(&Clients, "acme"), Ok(3), "the whole name wins over a part of another");
        assert_eq!(client_id(&Clients, "birch"), Ok(5));
        assert_eq!(client_id(&Clients, "4"), Ok(4));
        assert!(client_id(&Clients, "ac").unwrap_err().contains("Acme, Acme Dental"));
        assert!(client_id(&Clients, "zed").is_err() && client_id(&Clients, "99").is_err());
    }

    #[test]
    fn a_wrong_argument_is_refused_not_ignored() {
        let t = op("tickets").unwrap();
        let args = |v: Value| Args::check(t, v.as_object().unwrap().clone());
        assert!(args(json!({ "customer": "Acme" })).err().unwrap().contains("does not take customer"));
        assert!(args(json!({ "which": "late" })).err().unwrap().contains("breached"));
        assert!(args(json!({ "limit": "many" })).is_err());
        assert_eq!(args(json!({ "limit": "9999" })).unwrap().page(), (200, 0));
        assert!(Args::check(op("ticket").unwrap(), Map::new()).err().unwrap().contains("needs ticket"));
        assert_eq!(Args::check(op("ticket").unwrap(), json!({ "ticket": 42 }).as_object().unwrap().clone()).ok().unwrap().text("ticket"), Some("42"));
    }

    #[test]
    fn numbers_are_read_from_references() {
        assert_eq!((number_in("T-000042"), number_in("#42"), number_in("42"), number_in("none")), (Some(42), Some(42), Some(42), None));
    }

    #[test]
    fn a_page_says_when_there_is_more() {
        let r = json!({ "total": 3, "rows": [{ "a": 1 }] });
        assert_eq!(page("list", &r, "a", 0)["more"], "2 more: ask again with offset 1");
        assert!(page("list", &r, "a", 2).get("more").is_none());
    }
}
