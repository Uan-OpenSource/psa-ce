//! Reports: an overview of cards, the starred ones first, then each report over a date range.
//! Every figure and table comes from the server, which also makes the PDF and CSV files.

use crate::State;
use crate::files::{self, After};
use crate::accounting::Pick;
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{date_box, right, subnav, subnav_item};
use rune::{Cursor, El, GrowthSpec, ScrollSpec, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

struct Kind {
    key: &'static str,
    label: &'static str,
    area: &'static str,
    hint: &'static str,
    /// What the role needs besides seeing reports.
    needs: &'static [&'static str],
}

const MONEY: &str = "dashboard_money.view";

const KINDS: [Kind; 7] = [
    Kind { key: "tickets", label: "Tickets", area: "Service", hint: "Volume, ageing, by board, client and tech", needs: &[] },
    Kind { key: "sla", label: "SLA", area: "Service", hint: "Met on time and breaches by priority", needs: &[] },
    Kind { key: "utilisation", label: "Utilisation", area: "Time", hint: "Billable and non-billable hours per tech", needs: &[] },
    Kind { key: "revenue", label: "Revenue", area: "Money", hint: "Invoiced, collected, recurring, by client and service", needs: &[MONEY] },
    Kind { key: "satisfaction", label: "Satisfaction", area: "Service", hint: "Survey scores by tech, board and client", needs: &[] },
    Kind { key: "profit", label: "Profit", area: "Money", hint: "Revenue, cost, profit and margin by client, contract, service and project", needs: &[MONEY, "action.see_costs"] },
    Kind { key: "assignments", label: "Assignment changes", area: "Service", hint: "Who handed what to whom, and team moves", needs: &["tickets.view"] },
];

#[derive(Deserialize, Clone)]
pub struct Figure {
    id: String,
    label: String,
    value: String,
}

#[derive(Deserialize, Clone)]
pub struct Table {
    id: String,
    title: String,
    columns: Vec<String>,
    numeric: Vec<bool>,
    rows: Vec<Vec<String>>,
    total: Option<Vec<String>>,
}

#[derive(Deserialize, Clone)]
pub struct View {
    period: String,
    figures: Vec<Figure>,
    tables: Vec<Table>,
    notes: Vec<String>,
}

#[derive(Default)]
pub struct Reports {
    /// The open report; none is the overview.
    open: Option<&'static str>,
    /// None until read, so the cards do not move under a click.
    favourites: Option<Vec<String>>,
    picks: Vec<Pick>,
    from: TextEdit,
    to: TextEdit,
    range: (String, String),
    view: Option<View>,
    /// Each table's column widths, worked out once.
    widths: Vec<Vec<f32>>,
}

/// The reports this person may open.
fn kinds(s: &State) -> impl Iterator<Item = &'static Kind> {
    let me = s.me.clone().unwrap_or_default();
    KINDS.iter().filter(move |k| k.needs.iter().all(|n| me.can(n)))
}

pub fn load(s: &mut State) {
    s.reports = Reports::default();
    s.ask("report_favourites", json!({}), |s, f: Vec<String>| s.reports.favourites = Some(f));
    s.ask("report_picks", json!({}), |s, picks: Vec<Pick>| {
        if let Some(p) = picks.first() {
            set_range(&mut s.reports, p);
        }
        s.reports.picks = picks;
        work_out(s);
    });
}

/// Someone else changed something: the open report is worked out again for the same choices.
pub fn refresh(s: &mut State) {
    work_out(s);
}

fn set_range(r: &mut Reports, p: &Pick) {
    r.from = TextEdit::new(p.from.clone());
    r.to = TextEdit::new(p.to.clone());
    r.range = (p.from.clone(), p.to.clone());
}

fn args(r: &Reports) -> Option<Value> {
    let kind = r.open?;
    (!r.range.0.is_empty()).then(|| json!({ "kind": kind, "from": r.range.0, "to": r.range.1 }))
}

/// Asks for the open report over the range.
fn work_out(s: &mut State) {
    s.reports.view = None;
    s.error = None;
    let Some(want) = args(&s.reports) else { return };
    s.ask("report", want.clone(), move |s, v: View| {
        // Another report or range has been asked for meanwhile.
        if args(&s.reports).as_ref() == Some(&want) {
            show_view(&mut s.reports, v);
        }
    });
}

fn show_view(r: &mut Reports, v: View) {
    r.widths = v.tables.iter().map(widths).collect();
    r.view = Some(v);
}

fn apply(s: &mut State) {
    let r = &mut s.reports;
    let typed = (r.from.text.trim().to_string(), r.to.text.trim().to_string());
    if typed != r.range && !typed.0.is_empty() && !typed.1.is_empty() {
        r.range = typed;
        work_out(s);
    }
}

fn open(s: &mut State, kind: Option<&'static str>) {
    if s.reports.open != kind {
        s.reports.open = kind;
        work_out(s);
    }
}

fn star(s: &mut State, kind: &'static str, on: bool) {
    s.change("set_report_favourite", json!({ "kind": kind, "on": on }), |s, f: Vec<String>| s.reports.favourites = Some(f));
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.reports.favourites = Some(ask.get("set_report_favourite", json!({ "kind": "sla", "on": true }))?);
    Ok(())
}

fn scene_of(s: &mut State, ask: &Ask, kind: &'static str) -> Result<(), String> {
    let picks: Vec<Pick> = ask.get("report_picks", json!({}))?;
    // This year, which in the sample data has the most in it.
    let year = picks.iter().find(|p| p.label == "This year").ok_or("no year")?;
    set_range(&mut s.reports, year);
    s.reports.picks = picks.clone();
    s.reports.open = Some(kind);
    let v = ask.get("report", args(&s.reports).ok_or("nothing to ask")?)?;
    show_view(&mut s.reports, v);
    Ok(())
}

pub fn scene_tickets(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene_of(s, ask, "tickets")
}

pub fn scene_revenue(s: &mut State, ask: &Ask) -> Result<(), String> {
    scene_of(s, ask, "revenue")
}

/// How much room a table has, inside its box.
const ROOM: f32 = 1040.0;
const GAP: f32 = 10.0;

/// Columns as wide as their longest words, shared out to fill the table.
fn widths(t: &Table) -> Vec<f32> {
    let longest = |i: usize| t.rows.iter().take(300).chain(t.total.as_ref()).map(|r| r.get(i).map_or(0, |c| c.chars().count())).max().unwrap_or(0);
    let mut out: Vec<f32> = t.columns.iter().enumerate().map(|(i, name)| (longest(i).max(name.chars().count()) as f32 * 7.0 + 8.0).clamp(40.0, 340.0)).collect();
    let room = ROOM - GAP * out.len().saturating_sub(1) as f32;
    let used: f32 = out.iter().sum();
    let share = room / used.max(1.0);
    for w in &mut out {
        *w *= share.min(1.6);
    }
    out
}

fn line(cells: &[String], widths: &[f32], numeric: &[bool], f: rune::TextStyle, c: rune::Color, p: &Pal) -> El {
    cells.iter().enumerate().fold(row().w_full().h(24.0).min_h(24.0).px(10.0).gap(GAP).items_center().border_sides([0.0, 0.0, 1.0, 0.0], p.line), |out, (i, x)| {
        let w = widths.get(i).copied().unwrap_or(80.0);
        let word = cut(x.clone(), f, c);
        out.child(col().w(w).min_w(w).child(if numeric.get(i) == Some(&true) { right(word) } else { word }))
    })
}

fn table(n: usize, v: &Table, widths: &[f32], p: &Pal) -> El {
    let light = p.light;
    let count = v.rows.len();
    let body = if count == 0 {
        row().key("none").px(10.0).h(24.0).items_center().child(t("Nothing in this range.", BODY, p.muted))
    } else {
        // Only the rows in view are built: a report may list thousands.
        col().key("body").w_full().h((count as f32 * 24.0).min(384.0)).min_h(0.0).scroll(ScrollSpec::default()).child(
            col().key("rows").w_full().growth(GrowthSpec::default()).virtual_rows(count, 24.0, |_: &State, i| i.to_string().into(), move |s: &State, i| {
                let p = pal(light);
                let r = &s.reports;
                match r.view.as_ref().and_then(|v| v.tables.get(n)) {
                    Some(t) => line(&t.rows[i], &r.widths[n], &t.numeric, BODY, p.ink, &p),
                    None => row(),
                }
            }),
        )
    };
    let head = line(&v.columns, widths, &v.numeric, SMALL, p.muted, p).key("head");
    let total = v.total.as_ref().map(|r| line(r, widths, &v.numeric, STRONG, p.ink, p).key("total"));
    col().key(format!("table-{}", v.id)).w_full().gap(4.0)
        .child(row().key("title").gap(6.0).child(t(v.title.clone(), STRONG, p.ink)).child(t(format!("({count})"), BODY, p.muted)))
        .child(col().key("box").w_full().radius(6.0).fill(p.panel).border(1.0, p.line).child(head).child(body).children(total))
}

fn card_of(k: &'static Kind, starred: bool, p: &Pal) -> El {
    let (key, label) = (k.key, k.label);
    let star_button = row().key("star").w(26.0).min_w(26.0).h(26.0).center().radius(5.0).hover(p.ink.alpha(0.12)).cursor(Cursor::Pointer).focusable(true)
        .role("button").label(format!("Favourite: {label}")).checked(starred)
        .child(t(if starred { "★" } else { "☆" }, TITLE, if starred { p.accent } else { p.muted }))
        .on_press(move |s: &mut State| star(s, key, !starred));
    let words = col().key("open").w(0.0).grow(1.0).shrink().gap(4.0).cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{label} report"))
        .child(t(label, TITLE, p.ink))
        .child(t(k.hint, BODY, p.ink).wrap())
        .child(t(k.area, SMALL, p.muted))
        .on_press(move |s: &mut State| open(s, Some(key)));
    row().key(format!("report-{key}")).w(340.0).h(100.0).padding(10.0).gap(6.0).items_start().radius(6.0).fill(p.panel).border(1.0, p.line).hover_fill(p.sunk)
        .cursor(Cursor::Pointer).on_press(move |s: &mut State| open(s, Some(key)))
        .child(words)
        .child(star_button)
}

fn overview(s: &State, p: &Pal) -> El {
    let groups = s.reports.favourites.as_ref().map(|f| {
        let (starred, rest): (Vec<_>, Vec<_>) = kinds(s).partition(|k| f.iter().any(|x| x == k.key));
        let others = if starred.is_empty() { "All reports" } else { "Other reports" };
        [("Favourites", starred), (others, rest)].into_iter().filter(|g| !g.1.is_empty()).map(|(title, list)| {
            let starred = title == "Favourites";
            let rows = list.chunks(3).enumerate().map(|(i, three)| row().key(format!("cards-{i}")).gap(10.0).children(three.iter().map(|k| card_of(k, starred, p))));
            col().key(format!("group-{starred}")).gap(8.0).child(t(title, STRONG, p.ink).key("name")).children(rows)
        }).collect::<Vec<_>>()
    });
    col().key("overview").w_full().padding(14.0).gap(12.0)
        .child(t("Reports overview", TITLE, p.ink).key("title"))
        .child(t("Open a report from its card. Star the ones you use most to keep them at the top.", BODY, p.muted).key("about"))
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(groups.into_iter().flatten())
}

/// Saves the open report over its range as a PDF or a CSV.
fn save_report(s: &mut State, format: &'static str, after: After) {
    let Some(mut want) = args(&s.reports) else { return };
    let kind = s.reports.open.unwrap_or_default();
    want["format"] = json!(format);
    files::save(s, "save_report", want, format!("report:{kind}"), after);
}

fn file_buttons(p: &Pal) -> El {
    let one = |key: &'static str, label: &str, format: &'static str, after: After| button(key, label, false, p).on_press(move |s: &mut State| save_report(s, format, after));
    row().key("files").gap(8.0)
        .child(one("report-open-pdf", "Open PDF", "pdf", After::Open))
        .child(one("report-save-pdf", "Save PDF", "pdf", After::Nothing))
        .child(one("report-save-csv", "Save CSV", "csv", After::Nothing))
}

fn report(s: &State, kind: &str, p: &Pal) -> El {
    let r = &s.reports;
    let label = KINDS.iter().find(|k| k.key == kind).map_or("", |k| k.label);
    let picks = r.picks.iter().map(|x| {
        let pick = x.clone();
        button(format!("pick-{}", x.label), &x.label, r.range.0 == x.from && r.range.1 == x.to, p).on_press(move |s: &mut State| {
            set_range(&mut s.reports, &pick);
            work_out(s);
        })
    });
    let tools = row().key("range").w_full().gap(8.0).items_center()
        .child(date_box(&r.from, "report-from", "From", p, |s| &mut s.reports.from, apply))
        .child(date_box(&r.to, "report-to", "To", p, |s| &mut s.reports.to, apply))
        .children(picks);
    let busy = (r.view.is_none() && s.error.is_none()).then(|| t("Working it out...", BODY, p.muted).key("busy"));
    let shown = r.view.as_ref().map(|v| {
        let figures = v.figures.chunks(6).enumerate().map(|(i, some)| {
            row().key(format!("figures-{i}")).gap(8.0).children(some.iter().map(|f| {
                col().key(format!("figure-{}", f.id)).min_w(150.0).px(12.0).py(6.0).radius(6.0).fill(p.panel).border(1.0, p.line)
                    .child(t(f.value.clone(), TITLE, p.ink))
                    .child(t(f.label.clone(), BODY, p.muted))
            }))
        });
        col().key("answer").w_full().gap(10.0)
            .child(t(v.period.clone(), BODY, p.muted).key("period"))
            .children(figures)
            .children(v.notes.iter().enumerate().map(|(i, n)| t(n.clone(), BODY, p.muted).key(format!("note-{i}")).wrap()))
            .children(v.tables.iter().enumerate().map(|(i, x)| table(i, x, &r.widths[i], p)))
    });
    col().key(format!("report-{kind}")).w_full().padding(14.0).gap(10.0)
        .child(t(format!("{label} report"), TITLE, p.ink).key("title"))
        .child(tools)
        .children(r.view.is_some().then(|| file_buttons(p)))
        .children(files::saved(s, &format!("report:{kind}"), p))
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(busy)
        .children(shown)
}

pub fn view(s: &State, p: &Pal) -> El {
    let now = s.reports.open;
    let nav = kinds(s).fold(subnav("REPORTS", p).child(subnav_item("Overview", now.is_none(), p, |s| open(s, None))), |nav, k| {
        let key = k.key;
        nav.child(subnav_item(k.label, now == Some(key), p, move |s| open(s, Some(key))))
    });
    let part = match now {
        Some(kind) => report(s, kind, p),
        None => overview(s, p),
    };
    row().key("reports").w_full().h_full()
        .child(nav)
        .child(col().key(format!("scroll-{}", now.unwrap_or("overview"))).w(0.0).grow(1.0).shrink().h_full().scroll(ScrollSpec::default()).child(part))
}
