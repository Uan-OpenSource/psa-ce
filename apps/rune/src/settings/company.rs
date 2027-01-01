//! Our company: what heads and closes every invoice.

use super::{Settings, area, head, labelled, locked, may_change, save};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, field, pick};
use crate::State;
use crate::files::{self, Dialog};
use rune::{El, FileDialogOptions, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Stored {
    name: String,
    address: String,
    phone: String,
    email: String,
    tax_number: String,
    payment_instructions: String,
    terms_days: i64,
    time_zone: String,
}

#[derive(Deserialize)]
pub struct View {
    company: Stored,
    logo: Option<String>,
}

#[derive(Default)]
pub struct Company {
    loaded: bool,
    /// The boxes as they were read.
    saved: Vec<String>,
    name: TextEdit,
    address: TextEdit,
    phone: TextEdit,
    email: TextEdit,
    tax_number: TextEdit,
    payment: TextEdit,
    terms: TextEdit,
    zone: String,
    zones: Vec<String>,
    logo: bool,
    /// The logo as drawn here; none if it could not be read.
    picture: Option<rune::Pixels>,
}

impl Company {
    fn typed(&self) -> Vec<String> {
        let texts = [&self.name, &self.address, &self.phone, &self.email, &self.tax_number, &self.payment, &self.terms];
        texts.iter().map(|e| e.text.clone()).chain([self.zone.clone()]).collect()
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("company", json!({}), |s: &mut Settings, v: View| {
            let c = v.company;
            let f = &mut s.company;
            f.loaded = true;
            f.name = TextEdit::new(c.name);
            f.address = TextEdit::new(c.address);
            f.phone = TextEdit::new(c.phone);
            f.email = TextEdit::new(c.email);
            f.tax_number = TextEdit::new(c.tax_number);
            f.payment = TextEdit::new(c.payment_instructions);
            f.terms = TextEdit::new(c.terms_days.to_string());
            f.zone = c.time_zone;
            f.saved = f.typed();
            f.logo = v.logo.is_some();
            f.picture = v.logo.as_deref().and_then(picture);
        }),
        part("time_zones", json!({}), |s: &mut Settings, zones: Vec<String>| s.company.zones = zones),
    ]
}

/// The pixels of the logo the server sends as a `data:` address.
fn picture(data: &str) -> Option<rune::Pixels> {
    let bytes = psa_server::unbase64(data.split_once(";base64,")?.1).ok()?;
    let (w, h, rgba) = rune::raster_rgba_contain(&bytes, 512, 192, rune::ImageLimits::default()).ok()?;
    Some(rune::Pixels::from_rgba(w, h, rgba))
}

fn choose_logo(s: &mut State) {
    let options = FileDialogOptions { title: "Company logo".to_string(), ..Default::default() }.filter("PNG or JPEG", &["png", "jpg", "jpeg"]);
    files::choose(s, Dialog::Open, options, |s, path| save(s, "set_logo_file", json!({ "path": path }), "Logo saved."));
}

pub fn submit(s: &mut State) {
    let f = &s.settings.company;
    if !f.loaded {
        return;
    }
    // Anything that is not a whole number goes as -1, so the server answers in its own words.
    let terms = f.terms.text.trim().parse::<i64>().ok().filter(|n| *n >= 0).unwrap_or(-1);
    let company = json!({
        "name": f.name.text, "address": f.address.text, "phone": f.phone.text, "email": f.email.text, "tax_number": f.tax_number.text,
        "payment_instructions": f.payment.text, "terms_days": terms, "time_zone": f.zone,
    });
    save(s, "save_company", json!({ "company": company }), "Company saved.");
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let f = &s.settings.company;
    let change = may_change(s);
    let out = col().key("company").w_full().gap(10.0)
        .child(head("Our company", "Printed at the top of every invoice, with the payment instructions under the totals. Invoices already finalized keep what they were issued with.", p));
    if !f.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let line = |edit: &TextEdit, key: &'static str, label: &str, width: f32, at: fn(&mut State) -> &mut TextEdit| {
        labelled(label, locked(field(edit, key, label, "", p, at, submit).w(width), change), p)
    };
    let mut zones = f.zones.clone();
    if !zones.contains(&f.zone) {
        zones.insert(0, f.zone.clone());
    }
    let options = zones.into_iter().map(|z| (z.clone(), z)).collect();
    let zone = pick(s, layer, "zone", "Billing time zone", f.zone.clone(), options, p, |s, z: String| s.settings.company.zone = z).w(260.0);
    let details = card("Company details", p)
        .child(line(&f.name, "company-name", "Company name", 320.0, |s| &mut s.settings.company.name))
        .child(labelled("Address", locked(area(&f.address, "company-address", "Address", 3, p, |s| &mut s.settings.company.address).w(320.0), change), p))
        .child(line(&f.phone, "company-phone", "Phone", 200.0, |s| &mut s.settings.company.phone))
        .child(line(&f.email, "company-email", "Email", 260.0, |s| &mut s.settings.company.email))
        .child(line(&f.tax_number, "company-tax", "Tax number", 200.0, |s| &mut s.settings.company.tax_number))
        .child(labelled("How to pay", locked(area(&f.payment, "company-pay", "Payment instructions", 4, p, |s| &mut s.settings.company.payment).w(320.0), change), p))
        .child(labelled("Payment terms", row().gap(8.0).items_center()
            .child(locked(field(&f.terms, "company-terms", "Payment terms days", "", p, |s| &mut s.settings.company.terms, submit).w(70.0), change))
            .child(t("days (0 is due on receipt)", BODY, p.muted)), p))
        .child(labelled("Billing time zone", locked(zone, change), p))
        .child(labelled("", row().gap(8.0).items_center()
            .child(locked(button("save-company", "Save company", true, p).h(28.0).on_press(submit), change))
            .child(t("Ctrl+S", BODY, p.muted)), p));
    let shown = match &f.picture {
        Some(px) => {
            // At most 96 high, within the card.
            let (w, h) = px.size();
            let scale = (96.0 / h.max(1) as f32).min(240.0 / w.max(1) as f32).min(1.0);
            col().key("logo-picture").w(w as f32 * scale).h(h as f32 * scale).min_h(h as f32 * scale).pixels(px).role("img").label("Company logo")
        }
        None => t(if f.logo { "A logo is on file and is printed on invoices." } else { "No logo." }, BODY, p.ink).key("logo-none").wrap(),
    };
    let logo = card("Logo", p)
        .child(shown)
        .child(t("PNG or JPEG; saved as soon as you choose it.", BODY, p.muted).wrap())
        .child(row().key("choose-row").child(locked(button("choose-logo", "Choose PNG or JPEG", false, p).on_press(choose_logo), change)))
        .children(f.logo.then(|| row().key("remove-row").child(locked(
            button("remove-logo", "Remove logo", false, p).on_press(|s: &mut State| save(s, "set_logo", json!({ "bytes": Value::Null }), "Logo removed.")),
            change,
        ))));
    out.child(row().key("cards").w_full().gap(12.0).items_start().child(col().w(520.0).child(details)).child(col().w(280.0).child(logo)))
}

/// The logo as it is drawn, for the tests to look at.
#[cfg(test)]
impl Settings {
    pub(crate) fn logo_picture(&self) -> Option<&rune::Pixels> {
        self.company.picture.as_ref()
    }
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.company;
    f.loaded && f.typed() != f.saved
}
