//! Money owed by age: every client that owes, by days past the due date. A client opens their
//! invoices, at the oldest unpaid one.

use crate::State;
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::right;
use rune::{Cursor, El, ScrollSpec, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Ageing {
    pub client_id: i64,
    pub client: String,
    pub current: String,
    pub days_1_30: String,
    pub days_31_60: String,
    pub over_60: String,
    pub total: String,
}

#[derive(Deserialize, Clone)]
pub struct View {
    pub rows: Vec<Ageing>,
    pub sum: Ageing,
    pub today: String,
}

#[derive(Default)]
pub struct Owed {
    pub view: Option<View>,
}

pub fn load(s: &mut State) {
    s.ask("money_owed", json!({}), |s, v: View| s.owed.view = Some(v));
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.owed.view = Some(ask.get("money_owed", json!({}))?);
    Ok(())
}

fn cells(r: &Ageing, name: El, p: &Pal) -> Vec<El> {
    let amount = |x: &str, f: rune::TextStyle| row().w(110.0).min_w(110.0).child(right(t(x, f, p.ink)));
    vec![
        row().key("client").w(0.0).grow(1.0).shrink().child(name),
        amount(&r.current, BODY).key("current"),
        amount(&r.days_1_30, BODY).key("d30"),
        amount(&r.days_31_60, BODY).key("d60"),
        amount(&r.over_60, BODY).key("over"),
        amount(&r.total, STRONG).key("total"),
    ]
}

fn line(key: String, p: &Pal) -> El {
    row().key(key).w_full().h(28.0).min_h(28.0).px(10.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line)
}

pub fn view(s: &State, p: &Pal) -> El {
    let v = s.owed.view.as_ref();
    let head = row().key("owed-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t("Money owed", TITLE, p.ink))
        .children(v.map(|v| t(format!("by days past the due date, on {}. Click a client to see its invoices.", v.today), BODY, p.muted)));
    let table = v.map(|v| {
        let name = |x: &str| row().w(0.0).grow(1.0).shrink().child(cut(x, SMALL, p.muted));
        let top = ["Current", "1–30 days", "31–60 days", "Over 60", "Owed"].iter()
            .fold(line("head".into(), p).child(name("Client")), |out, x| out.child(row().w(110.0).min_w(110.0).child(right(t(*x, SMALL, p.muted)))));
        let rows = v.rows.iter().map(|r| {
            let id = r.client_id;
            line(format!("owed-{id}"), p).hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Invoices of {}", r.client))
                .children(cells(r, cut(r.client.clone(), BODY, p.ink), p))
                .on_press(move |s: &mut State| crate::invoices::open_oldest_unpaid(s, id))
        });
        let none = v.rows.is_empty().then(|| line("none".into(), p).child(t("Nobody owes anything.", BODY, p.muted)));
        let sum = line("sum".into(), p).children(cells(&v.sum, cut(v.sum.client.clone(), STRONG, p.ink), p));
        col().key("ageing").w(900.0).radius(6.0).fill(p.panel).border(1.0, p.line).child(top).children(rows).children(none).child(sum)
    });
    col().key("owed").w_full().h_full()
        .child(head)
        .child(col().key("owed-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().padding(12.0).children(table)))
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
}
