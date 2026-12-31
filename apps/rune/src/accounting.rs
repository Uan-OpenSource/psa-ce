//! Accounting export: batches of finalized invoices, credit notes and payments, and the account
//! codes they post to. A batch's files are not saved here yet.

use crate::State;
use crate::files::{self, After};
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{checkbox, date_box, field, grid, right, subnav, subnav_item};
use rune::{El, ScrollSpec, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

/// A date range offered as a button.
#[derive(Deserialize, Clone)]
pub struct Pick {
    pub label: String,
    pub from: String,
    pub to: String,
}

#[derive(Deserialize)]
pub struct Totals {
    invoices: i64,
    credit_notes: i64,
    payments: i64,
}

#[derive(Deserialize)]
pub struct Preview {
    totals: Totals,
    /// Names still needing a code; the batch is refused until this is empty.
    missing: Vec<String>,
    said: String,
}

#[derive(Deserialize)]
pub struct Batch {
    id: i64,
    from: String,
    to: String,
    only_new: bool,
    made_by: Option<String>,
}

#[derive(Deserialize)]
pub struct BatchView {
    batch: Batch,
    when: String,
    said: String,
}

#[derive(Deserialize)]
pub struct CodeRow {
    key: String,
    group: String,
    name: String,
    code: String,
    said: String,
    retired: bool,
}

#[derive(Default)]
pub struct Accounting {
    /// Showing the account codes rather than the batches.
    codes_open: bool,
    picks: Vec<Pick>,
    pub from: TextEdit,
    to: TextEdit,
    /// The range the preview is of, and the batch would take.
    range: (String, String),
    /// Records already in a batch are taken again.
    all: bool,
    preview: Option<Preview>,
    batches: Option<Vec<BatchView>>,
    codes: Vec<(CodeRow, TextEdit)>,
}

/// Someone else changed something: the same dates worked out again, and the history.
pub fn refresh(s: &mut State) {
    if !s.accounting.range.0.is_empty() {
        preview(s);
    }
    batches(s);
}

pub fn load(s: &mut State) {
    let codes_open = s.accounting.codes_open;
    s.accounting = Accounting { codes_open, ..Default::default() };
    // The picks are Reports': a role that exports but may not see reports types its dates.
    s.ask("report_picks", json!({}), |s, picks: Vec<Pick>| {
        if let Some(p) = first_pick(&picks) {
            set_range(&mut s.accounting, &p.from, &p.to);
            preview(s);
        }
        s.accounting.picks = picks;
    });
    batches(s);
    if codes_open {
        codes(s);
    }
}

fn preview_args(a: &Accounting) -> Value {
    json!({ "from": a.range.0, "to": a.range.1, "onlyNew": !a.all })
}

fn preview(s: &mut State) {
    let a = &mut s.accounting;
    a.preview = None;
    let args = preview_args(a);
    let want = args.clone();
    s.ask("export_preview", args, move |s, p: Preview| {
        // A later range has been asked for meanwhile.
        if preview_args(&s.accounting) == want {
            s.accounting.preview = Some(p);
        }
    });
}

fn batches(s: &mut State) {
    s.ask("export_batches", json!({}), |s, list: Vec<BatchView>| s.accounting.batches = Some(list));
}

fn codes(s: &mut State) {
    s.ask("account_codes", json!({}), |s, rows: Vec<CodeRow>| s.accounting.codes = with_edits(rows));
}

fn with_edits(rows: Vec<CodeRow>) -> Vec<(CodeRow, TextEdit)> {
    rows.into_iter().map(|r| {
        let edit = TextEdit::new(r.code.clone());
        (r, edit)
    }).collect()
}

fn set_range(a: &mut Accounting, from: &str, to: &str) {
    a.from = TextEdit::new(from.to_string());
    a.to = TextEdit::new(to.to_string());
    a.range = (from.to_string(), to.to_string());
}

/// Takes what is typed in the two boxes, if it is another range.
fn apply(s: &mut State) {
    let a = &mut s.accounting;
    let typed = (a.from.text.trim().to_string(), a.to.text.trim().to_string());
    if typed != a.range && !typed.0.is_empty() && !typed.1.is_empty() {
        a.range = typed;
        s.error = None;
        s.note = None;
        preview(s);
    }
}

/// Last month, else the first offered.
fn first_pick(picks: &[Pick]) -> Option<Pick> {
    picks.iter().find(|p| p.label == "Last month").or_else(|| picks.first()).cloned()
}

fn show(s: &mut State, codes_open: bool) {
    s.accounting.codes_open = codes_open;
    s.error = None;
    s.note = None;
    if codes_open {
        codes(s);
    } else if !s.accounting.range.0.is_empty() {
        // A code set meanwhile changes what is missing.
        preview(s);
    }
}

fn make(s: &mut State) {
    apply(s);
    let args = preview_args(&s.accounting);
    s.change("make_export_batch", args, |s, id: i64| {
        s.note = Some(format!("Batch {id} made."));
        preview(s);
        batches(s);
    });
}

/// Saves the codes that were changed, one after another; a refusal stops and keeps what is typed.
fn save_next(s: &mut State, mut left: Vec<(String, String)>, done: usize) {
    let Some((key, code)) = left.pop() else {
        s.note = Some(format!("Saved {done} code{}.", if done == 1 { "" } else { "s" }));
        codes(s);
        return;
    };
    s.change("set_account_code", json!({ "key": key, "code": code }), move |s, _: Value| save_next(s, left, done + 1));
}

fn save_codes(s: &mut State) {
    let changed: Vec<(String, String)> = s.accounting.codes.iter().rev().filter(|(r, e)| r.code != e.text).map(|(r, e)| (r.key.clone(), e.text.clone())).collect();
    if changed.is_empty() {
        s.error = None;
        s.note = Some("Nothing changed.".into());
    } else {
        save_next(s, changed, 0);
    }
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let picks: Vec<Pick> = ask.get("report_picks", json!({}))?;
    let a = &mut s.accounting;
    // This year, which in the sample data has something to take.
    let p = picks.iter().find(|p| p.label == "This year").ok_or("no year")?.clone();
    set_range(a, &p.from, &p.to);
    a.picks = picks;
    a.preview = Some(ask.get("export_preview", preview_args(a))?);
    a.batches = Some(ask.get("export_batches", json!({}))?);
    Ok(())
}

pub fn scene_codes(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.accounting.codes_open = true;
    s.accounting.codes = with_edits(ask.get("account_codes", json!({}))?);
    Ok(())
}

/// A batch's files, saved in the documents folder's Exports.
fn batch_files(batch: i64, p: &Pal) -> El {
    let one = |format: &'static str, label: &str| {
        button(format!("file-{format}"), label, false, p).h(22.0).label(format!("{label} of batch {batch}"))
            .on_press(move |s: &mut State| files::save(s, "save_export", json!({ "batchId": batch, "format": format }), "accounting", After::Nothing))
    };
    row().gap(6.0).child(one("csv", "CSV")).child(one("nummly_customers", "Nummly customers")).child(one("nummly_items", "Nummly items"))
}

fn batch_part(s: &State, p: &Pal) -> El {
    let a = &s.accounting;
    let picks = a.picks.iter().map(|x| {
        let (from, to) = (x.from.clone(), x.to.clone());
        button(format!("pick-{}", x.label), &x.label, a.range == (from.clone(), to.clone()), p).on_press(move |s: &mut State| {
            set_range(&mut s.accounting, &from, &to);
            s.error = None;
            s.note = None;
            preview(s);
        })
    });
    let range = row().key("range").w_full().gap(8.0).items_center()
        .child(date_box(&a.from, "batch-from", "From", p, |s| &mut s.accounting.from, apply))
        .child(date_box(&a.to, "batch-to", "To", p, |s| &mut s.accounting.to, apply))
        .children(picks)
        .child(checkbox("only-new", "Only records not exported before", "Only records not exported before", !a.all, p, |s: &mut State| {
            s.accounting.all = !s.accounting.all;
            preview(s);
        }));
    let preview_card = a.preview.as_ref().map(|v| {
        let nothing = v.totals.invoices == 0 && v.totals.credit_notes == 0 && v.totals.payments == 0;
        let said = if !nothing {
            format!("This batch would take {}.", v.said)
        } else if !a.all {
            "Nothing new to export in this range: everything in it is in an earlier batch, or there is nothing yet.".into()
        } else {
            "Nothing to export in this range.".into()
        };
        let missing = (!v.missing.is_empty()).then(|| {
            col().key("missing").w_full().gap(6.0).items_start()
                .child(banner(&format!("Give these an account code first: {}.", v.missing.join(", ")), true, p))
                .child(button("to-codes", "Account codes", false, p).on_press(|s: &mut State| show(s, true)))
        });
        let ready = !nothing && v.missing.is_empty();
        col().key("preview").w(760.0).padding(10.0).gap(8.0).radius(6.0).fill(p.panel).border(1.0, p.line).items_start()
            .child(t(said, BODY, p.ink).wrap())
            .children(missing)
            .children(ready.then(|| button("make-batch", "Make the batch", true, p).on_press(make)))
    });
    let history = a.batches.as_ref().map(|list| {
        if list.is_empty() {
            return t("No batches yet.", BODY, p.muted).key("history");
        }
        let rows = list.iter().map(|b| {
            let word = |w: String| t(w, BODY, p.ink).wrap();
            let range = format!("{} to {}{}", b.batch.from, b.batch.to, if b.batch.only_new { "" } else { " (all)" });
            let made = match &b.batch.made_by {
                Some(by) => format!("{}, {by}", b.when),
                None => b.when.clone(),
            };
            (format!("batch-{}", b.batch.id), vec![right(word(b.batch.id.to_string())), word(range), word(made), word(b.said.clone()), batch_files(b.batch.id, p)])
        }).collect();
        col().key("history").w_full().px(10.0).radius(6.0).fill(p.panel).border(1.0, p.line)
            .child(grid(&[(">Batch", 50.0), ("Range", 210.0), ("Made", 200.0), ("Took", 0.0), ("Files", 320.0)], rows, p))
    });
    col().key("batches").w_full().padding(14.0).gap(10.0)
        .child(t("Export batches", TITLE, p.ink).key("title"))
        .child(range)
        .children(preview_card)
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|e| banner(e, false, p)))
        .child(t("History", STRONG, p.ink).key("history-head"))
        .children(history)
        .children(files::saved(s, "accounting", p))
        .child(t("The CSV has one row per invoice line, invoice tax, credit note and payment, each naming the account credited and the account debited. Nummly imports lists, not invoices: the Nummly files are the batch's customers and its services and items with their income accounts (File, Import list).", BODY, p.muted).key("about-files").wrap())
}

fn code_part(s: &State, p: &Pal) -> El {
    let rows = s.accounting.codes.iter().map(|(r, edit)| {
        let colour = if r.retired { p.muted } else { p.ink };
        let key = r.key.clone();
        let name = if r.retired { format!("{} (retired)", r.name) } else { r.name.clone() };
        let input = field(edit, format!("code-{}", r.key), &format!("Code for {}", r.name), "", p, move |s| {
            let rows = &mut s.accounting.codes;
            let i = rows.iter().position(|x| x.0.key == key).unwrap_or(0);
            &mut rows[i].1
        }, save_codes);
        (format!("row-code-{}", r.key), vec![t(r.group.clone(), BODY, p.muted), t(name, BODY, colour).wrap(), input, t(r.said.clone(), BODY, p.muted).wrap()])
    }).collect();
    let table = (!s.accounting.codes.is_empty()).then(|| {
        col().key("codes-table").w(860.0).px(10.0).radius(6.0).fill(p.panel).border(1.0, p.line)
            .child(grid(&[("For", 100.0), ("Name", 0.0), ("Code", 150.0), ("Last set", 240.0)], rows, p))
    });
    // The button stands above the list, which is longer than the window.
    let save = (!s.accounting.codes.is_empty()).then(|| row().key("save").gap(8.0).items_center().child(button("save-codes", "Save codes", true, p).on_press(save_codes)));
    col().key("codes").w_full().padding(14.0).gap(10.0)
        .child(t("Account codes", TITLE, p.ink).key("title"))
        .child(t("The account in your accounting app each kind of record posts to. A batch keeps the codes it was made with.", BODY, p.muted).key("about").wrap())
        .children(save)
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|e| banner(e, false, p)))
        .children(table)
}

pub fn view(s: &State, p: &Pal) -> El {
    let open = s.accounting.codes_open;
    let nav = subnav("ACCOUNTING", p)
        .child(subnav_item("Export batches", !open, p, |s| show(s, false)))
        .child(subnav_item("Account codes", open, p, |s| show(s, true)));
    let part = if open { code_part(s, p) } else { batch_part(s, p) };
    row().key("accounting").w_full().h_full()
        .child(nav)
        .child(col().key(if open { "codes-scroll" } else { "batch-scroll" }).w(0.0).grow(1.0).shrink().h_full().scroll(ScrollSpec::default()).child(part))
}
