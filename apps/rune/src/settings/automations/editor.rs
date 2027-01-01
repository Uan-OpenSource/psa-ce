//! The rule being written: its conditions and actions, and a dry run of it.

use super::*;

pub struct Line {
    /// The condition's field, or the action's kind.
    what: String,
    op: String,
    /// What is compared or set. A charge's quantity is kept apart.
    value: TextEdit,
    quantity: TextEdit,
}

impl Line {
    fn new(what: &str, op: &str, value: &str) -> Line {
        let (value, quantity) = if what == "add_charge" { value.split_once(':').unwrap_or((value, "")) } else { (value, "") };
        Line { what: what.to_string(), op: op.to_string(), value: TextEdit::new(value), quantity: TextEdit::new(quantity) }
    }

    /// The value as the server keeps it: a charge is "item" or "item:quantity".
    fn stored(&self) -> String {
        let q = self.quantity.text.trim();
        if self.what == "add_charge" && !q.is_empty() && !self.value.text.is_empty() { format!("{}:{q}", self.value.text) } else { self.value.text.clone() }
    }
}

pub struct Edit {
    id: i64,
    name: TextEdit,
    enabled: bool,
    trigger: String,
    board: Option<i64>,
    position: i64,
    stop_after: bool,
    conditions: Vec<Line>,
    actions: Vec<Line>,
    /// The rule as it was opened.
    start: Value,
}

impl Edit {
    pub fn changed(&self) -> bool {
        self.json() != self.start
    }

    fn json(&self) -> Value {
        let conditions: Vec<Value> = self.conditions.iter().map(|c| json!({ "field": c.what, "op": c.op, "value": c.stored() })).collect();
        let actions: Vec<Value> = self.actions.iter().map(|a| json!({ "kind": a.what, "value": a.stored() })).collect();
        json!({ "id": self.id, "name": self.name.text, "enabled": self.enabled, "trigger": self.trigger, "board_id": self.board,
            "position": self.position, "stop_after": self.stop_after, "conditions": conditions, "actions": actions })
    }
}

fn invoice(trigger: &str) -> bool {
    trigger.starts_with("invoice_")
}

fn first_action(trigger: &str) -> Line {
    Line::new(if invoice(trigger) { "open_client_ticket" } else { "add_tag" }, "", "")
}

/// Opens a stored rule to change, or a new one.
pub fn open(s: &mut State, id: Option<i64>) {
    if !may_change(s) {
        return;
    }
    s.error = None;
    s.note = None;
    let page = &mut s.settings.automations;
    page.dry = None;
    page.edit = match id {
        None => Some(Edit { id: 0, name: TextEdit::default(), enabled: false, trigger: "ticket_created".to_string(), board: None, position: 0, stop_after: false,
            conditions: Vec::new(), actions: vec![first_action("ticket_created")], start: Value::Null }),
        Some(id) => page.view.iter().flat_map(|v| &v.rules).find(|r| r.rule.id == id).map(|r| {
            let r = &r.rule;
            Edit { id, name: TextEdit::new(r.name.clone()), enabled: r.enabled, trigger: r.trigger.clone(), board: r.board_id, position: r.position, stop_after: r.stop_after,
                conditions: r.conditions.iter().map(|c| Line::new(&c.field, &c.op, &c.value)).collect(),
                actions: r.actions.iter().map(|a| Line::new(&a.kind, "", &a.value)).collect(), start: Value::Null }
        }),
    };
    if let Some(e) = &mut page.edit {
        e.start = e.json();
    }
}

fn close(s: &mut State) {
    s.settings.automations.edit = None;
    s.settings.automations.dry = None;
}

fn save(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let Some(e) = &s.settings.automations.edit else { return };
    let args = json!({ "rule": e.json() });
    s.change("save_automation", args, |s, _: i64| {
        close(s);
        s.note = Some("Rule saved.".to_string());
        refresh(s);
    });
}

fn dry_run(s: &mut State) {
    let Some(e) = &s.settings.automations.edit else { return };
    let args = json!({ "rule": e.json() });
    s.error = None;
    s.note = None;
    s.settings.automations.dry = None;
    s.ask("automation_dry_run", args, |s, v: Vec<Dry>| s.settings.automations.dry = Some(v));
}

fn change(s: &mut State, f: impl FnOnce(&mut Edit)) {
    if let Some(e) = &mut s.settings.automations.edit {
        f(e);
    }
}

fn lines(e: &mut Edit, action: bool) -> &mut Vec<Line> {
    if action { &mut e.actions } else { &mut e.conditions }
}

/// A box of the editor; `at` finds what it edits.
fn text(edit: &TextEdit, key: String, label: &str, hint: &str, p: &Pal, at: impl Fn(&mut Edit) -> Option<&mut TextEdit> + 'static) -> El {
    field(edit, key, label, hint, p, move |s: &mut State| {
        let page = &mut s.settings.automations;
        match page.edit.as_mut().and_then(&at) {
            Some(edit) => edit,
            None => &mut page.lost,
        }
    }, save)
}

/// The box or list for a value of this kind.
#[allow(clippy::too_many_arguments)]
fn value(s: &State, v: &View, line: &Line, kind: &str, action: bool, i: usize, label: &str, p: &Pal, layer: &mut Vec<El>) -> El {
    let id = format!("{}-value-{i}", if action { "action" } else { "condition" });
    let options = match kind {
        "board" => Some(&v.boards),
        "client" => Some(&v.clients),
        "priority" => Some(&v.priorities),
        "status" => Some(&v.statuses),
        "email_template" => Some(&v.email_templates),
        "canned" => Some(&v.canned),
        "tech" => Some(&v.techs),
        _ => None,
    };
    let set = move |s: &mut State, key: String| {
        change(s, |e| {
            if let Some(l) = lines(e, action).get_mut(i) {
                l.value = TextEdit::new(key);
            }
        })
    };
    if kind == "charge" {
        let now = &line.value.text;
        let item = v.charge_items.iter().find(|c| c.key == *now);
        let current = item.map_or_else(|| "Choose a charge item...".to_string(), |c| c.label.clone());
        let list = v.charge_items.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
        let chosen = pick(s, layer, id.clone(), label, current, list, p, set).w(220.0);
        let hint = if item.is_some_and(|c| c.hourly) { "minutes (60)" } else { "units (1)" };
        let quantity = text(&line.quantity, format!("quantity-{i}"), &format!("{label} quantity"), hint, p, move |e| e.actions.get_mut(i).map(|l| &mut l.quantity)).w(100.0);
        return row().gap(4.0).child(chosen).child(quantity);
    }
    if let Some(options) = options {
        let none = if kind == "tech" { "Nobody (unassign)" } else if kind == "email_template" && options.is_empty() { "No email templates yet (Settings > Document templates)" } else { "Choose..." };
        let current = options.iter().find(|c| c.key == line.value.text).map_or_else(|| none.to_string(), |c| c.label.clone());
        let list = std::iter::once((none.to_string(), String::new())).chain(options.iter().map(|c| (c.label.clone(), c.key.clone()))).collect();
        return pick(s, layer, id, label, current, list, p, set).w(220.0);
    }
    let hint = match kind {
        "money" => "e.g. 500 or 1200.50",
        "number" => "e.g. 7",
        "hour" => "e.g. 18-8 or 9",
        "weekday" => "1 = Monday ... 7; e.g. 1-5",
        _ => "",
    };
    text(&line.value, id, label, hint, p, move |e| lines(e, action).get_mut(i).map(|l| &mut l.value)).w(220.0)
}

fn action_kind(kind: &str) -> &'static str {
    match kind {
        "set_priority" => "priority",
        "set_status" => "status",
        "set_board" => "board",
        "assign" => "tech",
        "send_email" => "email_template",
        "send_canned_reply" => "canned",
        "add_charge" => "charge",
        _ => "text",
    }
}

fn remove(action: bool, i: usize, p: &Pal) -> El {
    let what = if action { "action" } else { "condition" };
    button(format!("remove-{what}-{i}"), "Remove", false, p).h(28.0).label(format!("Remove {what} {}", i + 1)).on_press(move |s: &mut State| {
        change(s, |e| {
            let list = lines(e, action);
            if i < list.len() {
                list.remove(i);
            }
        })
    })
}

fn condition_row(s: &State, v: &View, e: &Edit, i: usize, line: &Line, p: &Pal, layer: &mut Vec<El>) -> El {
    let n = i + 1;
    let of = v.fields.iter().find(|f| f.key == line.what);
    let allowed = v.fields.iter().filter(|f| if invoice(&e.trigger) { matches!(f.key.as_str(), "client" | "amount" | "days_late") } else { !matches!(f.key.as_str(), "amount" | "days_late") });
    let current = of.map_or_else(|| line.what.clone(), |f| f.label.clone());
    let fields = allowed.map(|f| (f.label.clone(), (f.key.clone(), f.ops.first().map_or_else(String::new, |o| o.key.clone())))).collect();
    let which = pick(s, layer, format!("condition-field-{i}"), &format!("Condition {n} field"), current, fields, p, move |s, (field, op): (String, String)| {
        change(s, |e| {
            if let Some(l) = e.conditions.get_mut(i) {
                *l = Line::new(&field, &op, "");
            }
        })
    }).w(180.0);
    let ops: &[Choice] = of.map_or(&[], |f| f.ops.as_slice());
    let current = ops.iter().find(|o| o.key == line.op).map_or_else(|| line.op.clone(), |o| o.label.clone());
    let ops = ops.iter().map(|o| (o.label.clone(), o.key.clone())).collect();
    let op = pick(s, layer, format!("condition-op-{i}"), &format!("Condition {n} comparison"), current, ops, p, move |s, op: String| {
        change(s, |e| {
            if let Some(l) = e.conditions.get_mut(i) {
                l.op = op;
            }
        })
    }).w(130.0);
    let kind = of.map_or("text", |f| f.values.as_str());
    let value = value(s, v, line, kind, false, i, &format!("Condition {n} value"), p, layer);
    row().key(format!("condition-{i}")).gap(6.0).items_center().child(which).child(op).child(value).child(remove(false, i, p))
}

fn action_row(s: &State, v: &View, e: &Edit, i: usize, line: &Line, p: &Pal, layer: &mut Vec<El>) -> El {
    let n = i + 1;
    let allowed = v.actions.iter().filter(|a| if invoice(&e.trigger) { matches!(a.key.as_str(), "open_client_ticket" | "send_email" | "add_charge") } else { a.key != "open_client_ticket" });
    let current = v.actions.iter().find(|a| a.key == line.what).map_or_else(|| line.what.clone(), |a| a.label.clone());
    let kinds = allowed.map(|a| (a.label.clone(), a.key.clone())).collect();
    let which = pick(s, layer, format!("action-kind-{i}"), &format!("Action {n} kind"), current, kinds, p, move |s, kind: String| {
        change(s, |e| {
            if let Some(l) = e.actions.get_mut(i) {
                *l = Line::new(&kind, "", "");
            }
        })
    }).w(200.0);
    let value = value(s, v, line, action_kind(&line.what), true, i, &format!("Action {n} value"), p, layer);
    row().key(format!("action-{i}")).gap(6.0).items_center().child(which).child(value).child(remove(true, i, p))
}

pub(super) fn view(s: &State, v: &View, e: &Edit, p: &Pal, layer: &mut Vec<El>) -> El {
    let name = text(&e.name, "rule-name".to_string(), "Rule name", "Name", p, |e| Some(&mut e.name)).w(380.0);
    let current = v.triggers.iter().find(|x| x.key == e.trigger).map_or_else(|| e.trigger.clone(), |x| x.label.clone());
    let triggers = v.triggers.iter().map(|x| (x.label.clone(), x.key.clone())).collect();
    let trigger = pick(s, layer, "rule-trigger", "Rule trigger", current, triggers, p, |s, to: String| {
        change(s, |e| {
            // Another kind of subject: the conditions, actions and board of the old one do not apply.
            if invoice(&to) != invoice(&e.trigger) {
                e.board = None;
                e.conditions.clear();
                e.actions = vec![first_action(&to)];
            }
            e.trigger = to;
        })
    }).w(220.0);
    let board = (!invoice(&e.trigger)).then(|| {
        let current = e.board.and_then(|b| v.boards.iter().find(|x| x.key == b.to_string())).map_or_else(|| "Every board".to_string(), |x| x.label.clone());
        let options = std::iter::once(("Every board".to_string(), None))
            .chain(v.boards.iter().filter_map(|x| x.key.parse::<i64>().ok().map(|id| (x.label.clone(), Some(id)))))
            .collect();
        pick(s, layer, "rule-board", "Rule board", current, options, p, |s, b: Option<i64>| change(s, |e| e.board = b)).w(160.0)
    });
    let conditions: Vec<El> = e.conditions.iter().enumerate().map(|(i, l)| condition_row(s, v, e, i, l, p, layer)).collect();
    let actions: Vec<El> = e.actions.iter().enumerate().map(|(i, l)| action_row(s, v, e, i, l, p, layer)).collect();
    let add_condition = button("add-condition", "Add condition", false, p).on_press(|s: &mut State| {
        change(s, |e| {
            let (field, op) = if invoice(&e.trigger) { ("days_late", "at_least") } else { ("priority", "is") };
            e.conditions.push(Line::new(field, op, ""));
        })
    });
    let add_action = button("add-action", "Add action", false, p).on_press(|s: &mut State| change(s, |e| {
        let line = first_action(&e.trigger);
        e.actions.push(line);
    }));
    let stop = checkbox("stop-after", "Stop after this rule", "When this rule runs, skip the rules after it for the same event", e.stop_after, p, |s: &mut State| change(s, |e| e.stop_after = !e.stop_after));
    let on = checkbox("rule-enabled", "Rule on", "On", e.enabled, p, |s: &mut State| change(s, |e| e.enabled = !e.enabled));
    let buttons = row().key("rule-buttons").gap(8.0)
        .child(button("save-rule", "Save rule", true, p).h(28.0).on_press(save))
        .child(button("dry-run", "Dry run", false, p).h(28.0).on_press(dry_run))
        .child(button("cancel-rule", "Cancel", false, p).h(28.0).on_press(close));
    let dry = s.settings.automations.dry.as_ref().map(|dry| {
        let fire = dry.iter().filter(|r| r.fires).count();
        let rows = dry.iter().enumerate().map(|(i, r)| {
            let detail = if r.fires { r.would.join("; ") } else { r.why.clone() };
            let word = |w: &str| t(w.to_string(), BODY, p.ink).wrap();
            (format!("dry-{i}"), vec![word(&r.ticket_ref), word(&r.title), word(if r.fires { "Would fire" } else { "Would not" }), t(detail, BODY, p.muted).wrap()])
        }).collect();
        col().key("dry").w_full().gap(4.0)
            .child(t(format!("Dry run on the {} most recently changed tickets: {fire} would fire. Nothing was changed.", dry.len()), STRONG, p.ink).wrap())
            .child(grid(&[("", 90.0), ("", 0.0), ("", 80.0), ("", 0.0)], rows, p))
    });
    card("Rule", p)
        .child(t("When it runs, what must hold, and what it does.", BODY, p.muted))
        .child(labelled("Name", name, p))
        .child(labelled("When", row().gap(6.0).items_center().child(trigger).children(board), p))
        .child(t("IF ALL OF THESE HOLD", SMALL, p.muted))
        .children(conditions)
        .child(row().key("add-condition-row").child(add_condition))
        .child(t("THEN, IN THIS ORDER", SMALL, p.muted))
        .children(actions)
        .child(row().key("add-action-row").child(add_action))
        .child(row().key("stop-row").child(stop))
        .child(row().key("on-row").child(on))
        .child(buttons)
        .children(dry)
}
