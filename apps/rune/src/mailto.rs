//! Who an email goes to: the address as typed, with the client's contacts to pick from. Invoices
//! and quotes use it.

use crate::State;
use crate::theme::*;
use crate::widgets::{field, pick};
use rune::{El, TextEdit, row};
use serde::Deserialize;

/// One contact with an email address, as the server lists who may be written to.
#[derive(Deserialize, Clone)]
pub struct Recipient {
    pub name: String,
    pub email: String,
}

#[derive(Default)]
pub struct To {
    pub address: TextEdit,
    list: Vec<Recipient>,
    /// The best one has had its turn: a box emptied since then stays empty.
    offered: bool,
}

impl To {
    /// The server lists the best one first, which is offered once, if nothing is typed by then.
    pub fn offer(&mut self, list: Vec<Recipient>) {
        if !self.offered && self.address.text.is_empty() {
            let mut address = TextEdit::new(list.first().map_or_else(String::new, |r| r.email.clone()));
            crate::widgets::carry(&self.address, &mut address);
            self.address = address;
        }
        self.offered |= !list.is_empty();
        self.list = list;
    }

    /// The typed address; nothing when the box is empty.
    pub fn typed(&self) -> Option<String> {
        Some(self.address.text.trim().to_string()).filter(|a| !a.is_empty())
    }
}

/// The "Email to" box (key `to-{key}`) and the list of contacts beside it (`pick-who-{key}`).
pub fn line(s: &State, layer: &mut Vec<El>, key: &str, to: &To, at: fn(&mut State) -> &mut To, p: &Pal) -> El {
    let contacts = (!to.list.is_empty()).then(|| {
        let options = to.list.iter().map(|r| (format!("{} <{}>", r.name, r.email), r.email.clone())).collect();
        let current = to.list.iter().find(|r| r.email == to.address.text.trim()).map_or("Contacts".to_string(), |r| r.name.clone());
        pick(s, layer, format!("who-{key}"), "Contact to email", current, options, p, move |s, email: String| at(s).address = TextEdit::new(email)).w(180.0)
    });
    row().key(format!("mail-{key}")).gap(8.0).items_center()
        .child(t("Email to", BODY, p.muted))
        .child(field(&to.address, format!("to-{key}"), "Email to", "name@example.com", p, move |s: &mut State| &mut at(s).address, |_| {}).w(300.0))
        .children(contacts)
}
