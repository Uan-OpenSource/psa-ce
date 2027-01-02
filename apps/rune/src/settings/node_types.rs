//! Node types: which asset types bill per node, and how a device kind from an RMM maps to one.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

const SOURCES: [(&str, &str); 3] = [("level", "Level"), ("action1", "Action1"), ("any", "Any RMM")];

#[derive(Deserialize, Clone)]
pub struct NodeType {
    id: i64,
    name: String,
    billable: bool,
    retired: bool,
    assets: i64,
}

#[derive(Deserialize)]
pub struct Rule {
    id: i64,
    pattern: String,
}

#[derive(Deserialize)]
pub struct RuleView {
    rule: Rule,
    source_label: String,
    type_name: String,
}

#[derive(Deserialize)]
pub struct Seen {
    source_label: String,
    kind: String,
    assets: i64,
    type_name: String,
}

#[derive(Deserialize)]
pub struct View {
    types: Vec<NodeType>,
    rules: Vec<RuleView>,
    default_type_id: Option<i64>,
    kinds: Vec<Seen>,
}

#[derive(Default)]
pub struct NodeTypes {
    view: Option<View>,
    source: Option<&'static str>,
    pattern: TextEdit,
    node_type: Option<i64>,
    new: TextEdit,
    renaming: Option<(i64, TextEdit)>,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

impl NodeTypes {
    /// The type a new rule names: the chosen one, else the first billable one.
    fn rule_type(&self) -> Option<i64> {
        let types = &self.view.as_ref()?.types;
        self.node_type.filter(|id| types.iter().any(|t| t.id == *id && !t.retired))
            .or_else(|| types.iter().find(|t| t.billable && !t.retired).or_else(|| types.iter().find(|t| !t.retired)).map(|t| t.id))
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("node_settings", json!({}), |s: &mut Settings, v: View| s.node_types.view = Some(v))]
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: String) {
    s.change(cmd, args, move |s, _: Value| {
        s.note = Some(said);
        s.settings.node_types.renaming = None;
        reload(s);
    });
}

fn save_type(s: &mut State, t: &NodeType, name: &str, retired: bool, said: String) {
    act(s, "save_node_type", json!({ "item": { "id": t.id, "name": name, "retired": retired, "billable": t.billable } }), said);
}

fn rename(s: &mut State) {
    let page = &s.settings.node_types;
    let Some((id, name)) = &page.renaming else { return };
    let Some(x) = page.view.iter().flat_map(|v| &v.types).find(|x| x.id == *id).cloned() else { return };
    let name = name.text.clone();
    let said = format!("{} is now called {}.", x.name, name.trim());
    save_type(s, &x, &name, x.retired, said);
}

fn add_type(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let name = s.settings.node_types.new.text.clone();
    let said = format!("Added the node type {} (billable).", name.trim());
    s.change("save_node_type", json!({ "item": { "id": 0, "name": name, "retired": false, "billable": true } }), move |s, _: i64| {
        s.settings.node_types.new = TextEdit::default();
        s.note = Some(said);
        reload(s);
    });
}

fn add_rule(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let page = &s.settings.node_types;
    let Some(type_id) = page.rule_type() else { return };
    let name = page.view.iter().flat_map(|v| &v.types).find(|x| x.id == type_id).map_or_else(|| "that type".to_string(), |x| x.name.clone());
    let pattern = page.pattern.text.clone();
    let said = format!("Devices whose kind contains “{}” are now {name}.", pattern.trim());
    let args = json!({ "rule": { "id": 0, "source": page.source.unwrap_or("level"), "pattern": pattern, "type_id": type_id } });
    s.change("save_node_rule", args, move |s, _: i64| {
        s.settings.node_types.pattern = TextEdit::default();
        s.note = Some(said);
        reload(s);
    });
}

fn types_card(s: &State, v: &View, p: &Pal) -> El {
    let page = &s.settings.node_types;
    let change = may_change(s);
    let rows = v.types.iter().map(|x| {
        let id = x.id;
        let renaming = page.renaming.as_ref().filter(|r| r.0 == id);
        let name = match renaming {
            Some((_, edit)) => locked(field(edit, format!("rename-type-{id}"), &format!("New name for {}", x.name), "", p, move |s: &mut State| {
                let page = &mut s.settings.node_types;
                match page.renaming.as_mut() {
                    Some((_, edit)) => edit,
                    None => &mut page.lost,
                }
            }, rename).w_full(), change),
            None => cut(if x.retired { format!("{} (retired)", x.name) } else { x.name.clone() }, BODY, if x.retired { p.muted } else { p.ink }),
        };
        let (label, billable) = (x.name.clone(), x.billable);
        let tick = checkbox(format!("billable-type-{id}"), &format!("{label} is a billable node"), "", billable, p, move |s: &mut State| {
            let said = format!("{label} {} a billable node type.", if billable { "is no longer" } else { "is" });
            act(s, "set_node_type_billable", json!({ "typeId": id, "billable": !billable }), said);
        });
        let first = if renaming.is_some() {
            button(format!("save-type-{id}"), "Save", false, p).on_press(rename)
        } else {
            let was = x.name.clone();
            button(format!("rename-{id}"), "Rename", false, p).label(format!("Rename {}", x.name)).on_press(move |s: &mut State| {
                let (lost, was) = (renamed(s), was.clone());
                crate::leave::swap(s, lost, move |s| s.settings.node_types.renaming = Some((id, TextEdit::new(was))));
            })
        };
        let (other, retired) = (x.clone(), x.retired);
        let retire = button(format!("retire-type-{id}"), if retired { "Restore" } else { "Retire" }, false, p)
            .label(format!("{} {}", if retired { "Restore" } else { "Retire" }, x.name))
            .on_press(move |s: &mut State| {
                let said = format!("{} {}.", other.name, if retired { "is back in use" } else { "is retired: new assets cannot use it" });
                save_type(s, &other, &other.name, !retired, said);
            });
        let cells = vec![name, t(x.assets.to_string(), BODY, p.muted), locked(tick, change && !(x.retired && !x.billable)), locked(first, change), locked(retire, change)];
        (format!("type-{id}"), cells)
    }).collect();
    let add = row().key("add-type-row").gap(8.0).items_center()
        .child(field(&page.new, "new-node-type", "New node type", "Kiosk, NAS, Camera", p, |s: &mut State| &mut s.settings.node_types.new, add_type).w(180.0))
        .child(button("add-node-type", "Add node type", false, p).h(28.0).on_press(add_type));
    card("Node types", p)
        .child(t("Which types bill per node.", BODY, p.muted))
        // Above the list, so it stays where it is however many types there are.
        .child(locked(add, change))
        .child(grid(&[("Type", 0.0), ("Assets", 45.0), ("Billable", 50.0), ("", 68.0), ("", 68.0)], rows, p))
}

fn rmm_card(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.node_types;
    let change = may_change(s);
    let active: Vec<&NodeType> = v.types.iter().filter(|x| !x.retired).collect();
    let name_of = |id: Option<i64>| active.iter().find(|x| Some(x.id) == id).map(|x| x.name.clone());
    let source = page.source.unwrap_or("level");
    let shown = SOURCES.iter().find(|x| x.0 == source).map_or(source, |x| x.1).to_string();
    let options = SOURCES.iter().map(|x| (x.1.to_string(), x.0)).collect();
    let source = pick(s, layer, "rule-source", "Rule source", shown, options, p, |s, k: &'static str| s.settings.node_types.source = Some(k)).w(100.0);
    let options = active.iter().map(|x| (x.name.clone(), x.id)).collect();
    let node = pick(s, layer, "rule-type", "Rule node type", name_of(page.rule_type()).unwrap_or_default(), options, p, |s, id: i64| s.settings.node_types.node_type = Some(id)).w(130.0);
    let adding = row().key("add-rule-row").gap(8.0).items_center()
        .child(source)
        .child(field(&page.pattern, "kind-contains", "Device kind contains", "server, laptop", p, |s: &mut State| &mut s.settings.node_types.pattern, add_rule).w(170.0))
        .child(node)
        .child(button("add-rule", "Add rule", false, p).h(28.0).on_press(add_rule));
    let none = "No default (first type)";
    let options = std::iter::once((none.to_string(), None)).chain(active.iter().map(|x| (x.name.clone(), Some(x.id)))).collect();
    let default = pick(s, layer, "default-type", "Default node type", name_of(v.default_type_id).unwrap_or_else(|| none.to_string()), options, p, |s, id: Option<i64>| {
        act(s, "set_node_default_type", json!({ "typeId": id }), "Default node type saved.".to_string());
    }).w(200.0);
    let apply = button("apply-rules", "Apply to assets now", false, p).h(28.0).on_press(|s: &mut State| {
        s.change("apply_node_rules", json!({}), |s, said: String| {
            s.note = Some(said);
            reload(s);
        });
    });
    let rules = v.rules.iter().map(|r| {
        let (id, pattern) = (r.rule.id, r.rule.pattern.clone());
        let remove = button(format!("remove-rule-{id}"), "Remove", false, p).label(format!("Remove rule {pattern}")).on_press(move |s: &mut State| {
            act(s, "remove_node_rule", json!({ "id": id }), format!("Removed the rule for “{pattern}”."));
        });
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        (format!("rule-{id}"), vec![word(&r.source_label), word(&r.rule.pattern), word(&r.type_name), locked(remove, change)])
    }).collect();
    let seen = v.kinds.iter().enumerate().map(|(i, k)| {
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        (format!("kind-{i}"), vec![word(&k.source_label), word(&k.kind), word(&k.assets.to_string()), word(&k.type_name)])
    }).collect();
    card("From the RMM", p)
        .child(t("When Level or Action1 adds or updates a device, its kind (Level's role, Action1's operating system) picks the node type: the source's own rules first, then the longest text the kind contains. A type someone chose on the asset is kept; the sync never changes it.", BODY, p.muted).wrap())
        .child(locked(adding, change))
        .child(row().key("default-row").gap(8.0).items_center().child(t("No rule matches:", BODY, p.ink)).child(locked(default, change)))
        .child(row().key("apply-row").gap(8.0).items_center().child(locked(apply, change)).child(t("Otherwise the next check of each RMM applies them.", BODY, p.muted)))
        .child(col().key("rules").w_full().child(grid(&[("From", 80.0), ("Device kind contains", 0.0), ("Node type", 140.0), ("", 68.0)], rules, p)))
        .child(t("DEVICE KINDS SEEN", SMALL, p.muted))
        .children(v.kinds.is_empty().then(|| empty("No device from an RMM yet.", p)))
        .children((!v.kinds.is_empty()).then(|| col().key("seen").w_full().child(grid(&[("From", 80.0), ("Device kind", 0.0), ("Assets", 50.0), ("Maps to", 120.0)], seen, p))))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.node_types;
    let out = col().key("node-types").w_full().gap(10.0).child(head("Node types",
        "A billable node type is one a Managed nodes contract line can bill per node, at the rate its contract gives the type. Node types and asset types are the same records: adding, renaming or retiring one here changes it in Asset types too, where its fields are edited. A type in use is retired, never deleted.", p));
    let Some(v) = &page.view else { return out.child(t("Loading…", BODY, p.muted)) };
    out.child(row().key("cards").w_full().gap(12.0).items_start()
        .child(col().key("types").w(420.0).min_w(420.0).child(types_card(s, v, p)))
        .child(col().key("rmm").w(0.0).grow(1.0).shrink().child(rmm_card(s, v, p, layer))))
}

/// A name being changed differs from the stored one.
fn renamed(s: &State) -> bool {
    let page = &s.settings.node_types;
    page.renaming.as_ref().is_some_and(|(id, typed)| page.view.iter().flat_map(|v| &v.types).any(|t| t.id == *id && typed.text.trim() != t.name))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.node_types;
    renamed(s) || !page.pattern.text.trim().is_empty() || !page.new.text.trim().is_empty()
}
