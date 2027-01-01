//! New and change an asset. A refusal from the server leaves what was typed.

use super::{AssetType, Detail, FieldValue, detail, list};
use crate::State;
use crate::theme::*;
use crate::widgets::{field, pick};
use rune::{El, TextEdit, Tx, col, row};
use serde_json::json;

/// One of the type's own fields being typed.
pub struct Own {
    pub name: String,
    pub kind: String,
    pub value: TextEdit,
}

#[derive(Default)]
pub struct Form {
    /// 0 is a new asset.
    pub id: i64,
    pub client: i64,
    pub kind: i64,
    pub location: Option<i64>,
    pub name: TextEdit,
    pub serial: TextEdit,
    pub hostname: TextEdit,
    pub manufacturer: TextEdit,
    pub model: TextEdit,
    pub warranty: TextEdit,
    pub notes: TextEdit,
    pub own: Vec<Own>,
    source: String,
    outside: String,
    hand: Vec<String>,
    /// What the form held when it was opened.
    start: String,
}

impl Form {
    /// A saved asset; every field is carried, so saving keeps them.
    pub fn of(d: &Detail) -> Form {
        let a = &d.asset;
        let text = |s: &str| TextEdit::new(s.to_string());
        let mut form = Form {
            id: a.id,
            client: a.client_id,
            kind: a.type_id,
            location: a.location_id,
            name: text(&a.name),
            serial: text(&a.serial),
            hostname: text(&a.hostname),
            manufacturer: text(&a.manufacturer),
            model: text(&a.model),
            warranty: text(a.warranty_end.as_deref().unwrap_or("")),
            notes: text(&a.notes),
            own: d.fields.iter().map(|FieldValue { name, kind, value }| Own { name: name.clone(), kind: kind.clone(), value: text(value) }).collect(),
            source: a.external_source.clone().unwrap_or_default(),
            outside: a.external_id.clone().unwrap_or_default(),
            hand: a.hand_fields.clone(),
            start: String::new(),
        };
        form.start = form.typed();
        form
    }

    /// Everything that can be typed or chosen. A type's field left empty is not a change.
    fn typed(&self) -> String {
        let own: Vec<(&String, &String)> = self.own.iter().filter(|o| !o.value.text.is_empty()).map(|o| (&o.name, &o.value.text)).collect();
        let texts = [&self.name, &self.serial, &self.hostname, &self.manufacturer, &self.model, &self.warranty, &self.notes].map(|e| &e.text);
        json!([self.client, self.kind, self.location, texts, own]).to_string()
    }

    pub fn changed(&self) -> bool {
        self.typed() != self.start
    }

    /// Makes room for the fields of the chosen type.
    fn fields_of(&mut self, types: &[AssetType]) {
        let Some(t) = types.iter().find(|t| t.id == self.kind) else { return };
        for f in t.fields.iter().filter(|f| !f.retired) {
            if !self.own.iter().any(|o| o.name == f.name) {
                self.own.push(Own { name: f.name.clone(), kind: f.kind.clone(), value: TextEdit::default() });
            }
        }
    }
}

pub fn new(s: &mut State, tx: &mut Tx) {
    if crate::leave::unsaved(s) {
        return crate::leave::ask(s, new);
    }
    blank(s);
    tx.focus_when_shown("af-name", false);
}

/// An empty form, of the filtered client if there is one.
pub fn blank(s: &mut State) {
    let a = &mut s.assets;
    let kind = a.picks.types.iter().find(|t| !t.retired).map_or(0, |t| t.id);
    let mut form = Form { kind, client: a.client.unwrap_or(0), ..Default::default() };
    form.fields_of(&a.picks.types);
    form.start = form.typed();
    (a.wanted, a.open) = (None, None);
    a.form = Some(form);
    s.error = None;
    s.note = None;
}

fn save(s: &mut State) {
    let Some(f) = &s.assets.form else { return };
    let new = f.id == 0;
    // A field of another type goes only if something is in it, so the server can say so.
    let of_type = |name: &str| s.assets.picks.types.iter().any(|t| t.id == f.kind && t.fields.iter().any(|x| x.name == name));
    let values: Vec<(String, String)> = f.own.iter().filter(|o| of_type(&o.name) || !o.value.text.trim().is_empty()).map(|o| (o.name.clone(), o.value.text.clone())).collect();
    let name = f.name.text.trim().to_string();
    let input = json!({
        "id": f.id,
        "client_id": f.client,
        "type_id": f.kind,
        "name": f.name.text.clone(),
        "location_id": f.location,
        "serial": f.serial.text.clone(),
        "warranty_end": f.warranty.text.clone(),
        "notes": f.notes.text.clone(),
        "external_source": f.source.clone(),
        "external_id": f.outside.clone(),
        "values": values,
        "hostname": f.hostname.text.clone(),
        "manufacturer": f.manufacturer.text.clone(),
        "model": f.model.text.clone(),
    });
    s.change("save_asset", json!({ "input": input }), move |s, id: i64| {
        s.assets.form = None;
        s.note = Some(format!("Saved {name}."));
        list(s);
        // A new asset is opened, to show what was stored.
        if new {
            s.assets.open = None;
        }
        s.assets.wanted = Some(id);
        detail(s);
    });
}

fn line(label: &str, value: El, p: &Pal) -> El {
    row().key(format!("line-{label}")).w_full().gap(8.0).items_center()
        .child(row().w(130.0).min_w(130.0).child(cut(label.to_string(), BODY, p.muted)))
        .child(col().w(0.0).grow(1.0).shrink().child(value))
}

macro_rules! typed {
    ($f:ident, $p:ident, $name:ident, $label:literal, $hint:literal) => {
        line(
            $label,
            field(&$f.$name, concat!("af-", stringify!($name)), concat!("Asset ", stringify!($name)), $hint, $p, |s: &mut State| &mut s.assets.form.get_or_insert_default().$name, save),
            $p,
        )
    };
}

pub fn view(s: &State, f: &Form, p: &Pal, layer: &mut Vec<El>) -> El {
    let picks = &s.assets.picks;
    let client = picks.clients.iter().find(|c| c.id == f.client).map(|c| c.name.clone()).unwrap_or_else(|| "Choose a client…".into());
    let clients = picks.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
    let client = pick(s, layer, "af-client", "Asset client", client, clients, p, |s, id| {
        let form = s.assets.form.get_or_insert_default();
        if form.client != id {
            (form.client, form.location) = (id, None);
        }
    });
    let kind = picks.types.iter().find(|t| t.id == f.kind).map(|t| t.name.clone()).unwrap_or_default();
    let kinds = picks.types.iter().filter(|t| !t.retired || t.id == f.kind).map(|t| (t.name.clone(), t.id)).collect();
    let kind = pick(s, layer, "af-type", "Asset type", kind, kinds, p, |s, id| {
        let form = s.assets.form.get_or_insert_default();
        form.kind = id;
        form.fields_of(&s.assets.picks.types);
    });
    let location = picks.locations.iter().find(|l| Some(l.id) == f.location).map(|l| l.name.clone()).unwrap_or_else(|| "None".into());
    let mut locations = vec![("None".to_string(), None)];
    locations.extend(picks.locations.iter().filter(|l| l.client_id == f.client).map(|l| (l.name.clone(), Some(l.id))));
    let location = pick(s, layer, "af-location", "Asset location", location, locations, p, |s, id| s.assets.form.get_or_insert_default().location = id);

    let fields = picks.types.iter().find(|t| t.id == f.kind).map(|t| t.fields.as_slice()).unwrap_or_default();
    let own = fields.iter().filter(|x| !x.retired).filter_map(|x| f.own.iter().position(|o| o.name == x.name)).map(|i| {
        let o = &f.own[i];
        let value = if o.kind == "yes_no" {
            let choice = |value: &'static str, label: &str| {
                button(format!("af-{i}-{value}"), label, o.value.text == value, p).h(28.0).label(format!("{}: {label}", o.name)).on_press(move |s: &mut State| {
                    s.assets.form.get_or_insert_default().own[i].value = TextEdit::new(value.to_string());
                })
            };
            row().gap(4.0).child(choice("", "Not recorded")).child(choice("yes", "Yes")).child(choice("no", "No"))
        } else {
            let hint = if o.kind == "date" { "2027-06-30" } else { "" };
            let text = field(&o.value, format!("af-own-{}", o.name), &format!("Field {}", o.name), hint, p, move |s: &mut State| &mut s.assets.form.get_or_insert_default().own[i].value, save);
            if o.kind == "date" {
                crate::picker::beside(text.w(140.0), format!("af-own-{}", o.name), &o.value.text, p, move |s| &mut s.assets.form.get_or_insert_default().own[i].value)
            } else {
                text
            }
        };
        line(&o.name, value, p)
    });
    let outside = (!f.source.is_empty()).then(|| {
        let kept = if f.hand.is_empty() { String::new() } else { format!(", but keeps the {} set here or by an import", f.hand.join(", ")) };
        col().key("outside").w_full().child(t(format!("From {} ({}): the next sync updates this asset{kept}.", f.source, f.outside), BODY, p.muted).wrap())
    });
    let new = f.id == 0;
    let buttons = row().key("buttons").w_full().gap(8.0)
        .child(button("af-save", if new { "Add asset" } else { "Save asset" }, true, p).h(28.0).on_press(save))
        .child(button("af-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| {
            s.assets.form = None;
            s.error = None;
        }));
    col().key("asset-form").w_full().padding(12.0).gap(6.0)
        .child(t(if new { "New asset" } else { "Change the asset" }, TITLE, p.ink))
        // Above the fields, so it is in reach whatever the type adds below.
        .child(buttons)
        .child(line("Client", client, p))
        .child(line("Node type", kind, p))
        .child(typed!(f, p, name, "Name", ""))
        .child(typed!(f, p, serial, "Serial", ""))
        .child(typed!(f, p, hostname, "Hostname", ""))
        .child(typed!(f, p, manufacturer, "Manufacturer", ""))
        .child(typed!(f, p, model, "Model", ""))
        .child(line("Warranty ends", crate::picker::beside(field(&f.warranty, "af-warranty", "Asset warranty", "2027-06-30", p, |s: &mut State| &mut s.assets.form.get_or_insert_default().warranty, save).w(140.0), "af-warranty", &f.warranty.text, p, |s| &mut s.assets.form.get_or_insert_default().warranty), p))
        .child(line("Location", location, p))
        .children(own)
        .child(typed!(f, p, notes, "Notes", ""))
        .children(outside)
}
