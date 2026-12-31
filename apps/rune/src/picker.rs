//! A calendar beside a date box: it writes the chosen day into the box, which can still be typed
//! in. The open calendar is drawn by the frame, over everything.

use crate::State;
use crate::schedule::dates::{add_days, date_of, days_of};
use crate::theme::*;
use rune::{Align, Cursor, El, Side, TextEdit, col, row};
use std::rc::Rc;

type At = Rc<dyn Fn(&mut State) -> &mut TextEdit>;

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub struct Calendar {
    id: String,
    year: i64,
    month: i64,
    /// The day the box names, to mark it.
    chosen: String,
    at: At,
    /// Added after the day when the box had no time: "" for a plain date, " 09:00" for a moment.
    time: &'static str,
    done: fn(&mut State),
}

/// The year and month "2027-01-31" is in.
fn month_of(date: &str) -> Option<(i64, i64)> {
    let y = date.get(..4)?.parse().ok()?;
    let m: i64 = date.get(5..7)?.parse().ok()?;
    (1..=12).contains(&m).then_some((y, m))
}

fn today() -> String {
    date_of(psa_server::psa_store::now().div_euclid(86_400))
}

/// The button that opens the calendar for the box `at` edits. `current` is what the box says now,
/// `time` what a moment gets when it had none, `done` runs after a day is chosen.
pub fn button_for(
    id: impl Into<String>,
    current: &str,
    time: &'static str,
    p: &Pal,
    at: impl Fn(&mut State) -> &mut TextEdit + 'static,
    done: fn(&mut State),
) -> El {
    let id = format!("cal-{}", id.into());
    let chosen = current.get(..10).filter(|d| month_of(d).is_some()).unwrap_or_default().to_string();
    let at: At = Rc::new(at);
    row().key(id.clone()).h(28.0).w(28.0).min_w(28.0).center().radius(5.0).fill(p.panel).border(1.0, p.line)
        .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label("Choose a date".to_string())
        .child(t("▦", BODY, p.muted))
        .on_press(move |s: &mut State| {
            if s.menu.as_ref() == Some(&id) {
                s.menu = None;
                return;
            }
            let (year, month) = month_of(&chosen).or_else(|| month_of(&today())).unwrap_or((2027, 1));
            s.menu = Some(id.clone());
            s.calendar = Some(Calendar { id: id.clone(), year, month, chosen: chosen.clone(), at: at.clone(), time, done });
        })
}

fn turn(s: &mut State, by: i64) {
    if let Some(c) = &mut s.calendar {
        let n = c.year * 12 + c.month - 1 + by;
        (c.year, c.month) = (n.div_euclid(12), n.rem_euclid(12) + 1);
    }
}

fn choose(s: &mut State, day: &str) {
    let Some(c) = &s.calendar else { return };
    let (at, time, done) = (c.at.clone(), c.time, c.done);
    s.menu = None;
    s.calendar = None;
    let edit = at(s);
    let rest = edit.text.get(10..).filter(|r| !r.trim().is_empty()).map_or_else(|| time.to_string(), str::to_string);
    *edit = TextEdit::new(format!("{day}{rest}"));
    done(s);
}

pub fn popup(s: &State, p: &Pal, layer: &mut Vec<El>) {
    let Some(c) = s.calendar.as_ref().filter(|c| s.menu.as_ref() == Some(&c.id)) else { return };
    let first = days_of(c.year, c.month, 1);
    let next = if c.month == 12 { days_of(c.year + 1, 1, 1) } else { days_of(c.year, c.month + 1, 1) };
    // 1970-01-01 was a Thursday, three days after a Monday.
    let lead = (first + 3).rem_euclid(7);
    let now = today();
    let start = date_of(first);
    let mut cells: Vec<El> = (0..lead).map(|i| row().key(format!("blank-{i}")).w(32.0).h(26.0)).collect();
    for n in 0..next - first {
        let day = add_days(&start, n);
        let on = day == c.chosen;
        let label = day.clone();
        cells.push(row().key(format!("day-{}", n + 1)).w(32.0).h(26.0).center().radius(4.0).fill(if on { p.fill } else { p.panel })
            .border(1.0, if day == now { p.accent } else { p.panel }).hover_fill(p.sel).cursor(Cursor::Pointer).focusable(true).role("button").label(label)
            .child(t(format!("{}", n + 1), BODY, if on { p.fill_ink } else { p.ink }))
            .on_press(move |s: &mut State| choose(s, &day)));
    }
    let names = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].map(|d| row().key(d).w(32.0).center().child(t(d, SMALL, p.muted)));
    let weeks: Vec<El> = {
        let mut weeks = Vec::new();
        let mut cells = cells.into_iter().peekable();
        while cells.peek().is_some() {
            weeks.push(row().key(format!("week-{}", weeks.len())).gap(2.0).children(cells.by_ref().take(7).collect::<Vec<_>>()));
        }
        weeks
    };
    let head = row().key("cal-head").w_full().gap(6.0).items_center()
        .child(button("cal-prev", "←", false, p).h(24.0).label("Previous month".to_string()).on_press(|s: &mut State| turn(s, -1)))
        .child(row().w(0.0).grow(1.0).justify_center().child(t(format!("{} {}", MONTHS[(c.month - 1) as usize], c.year), STRONG, p.ink).key("cal-title")))
        .child(button("cal-next", "→", false, p).h(24.0).label("Next month".to_string()).on_press(|s: &mut State| turn(s, 1)));
    layer.push(row().key("menu-backdrop").absolute(0.0, 0.0).w_full().h_full().on_press(|s: &mut State| s.menu = None));
    layer.push(col().key("calendar").anchored_fit(c.id.clone(), Side::Bottom, Align::Start, 2.0).padding(8.0).gap(2.0).radius(6.0)
        .fill(p.panel).border(1.0, p.line).on_escape(|s: &mut State, _| s.menu = None)
        .child(head)
        .child(row().key("names").gap(2.0).children(names))
        .children(weeks));
}

/// A date field with its calendar beside it.
pub fn beside(field: El, id: impl Into<String>, current: &str, p: &Pal, at: impl Fn(&mut State) -> &mut TextEdit + 'static) -> El {
    row().gap(4.0).items_center().child(field).child(button_for(id, current, "", p, at, |_| {}))
}

/// Accounting with the calendar of its From box open.
pub fn scene(s: &mut State, ask: &crate::backend::Ask) -> Result<(), String> {
    crate::accounting::scene(s, ask)?;
    let chosen = s.accounting.from.text.clone();
    let (year, month) = month_of(&chosen).ok_or("no date in the From box")?;
    s.menu = Some("cal-batch-from".into());
    s.calendar = Some(Calendar { id: "cal-batch-from".into(), year, month, chosen, at: Rc::new(|s: &mut State| &mut s.accounting.from), time: "", done: |_| {} });
    Ok(())
}
