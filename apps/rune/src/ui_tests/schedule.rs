//! The schedule: booking by drag, the layouts and views, the entry form and removal.

use super::Ui;
use super::drive::{Point, centre};
use rune::Key;

/// Somebody on the Schedule screen.
pub(super) fn schedule(who: &str) -> Ui {
    let mut ui = Ui::start(who);
    open(&mut ui);
    ui
}

fn open(ui: &mut Ui) {
    ui.click("nav-Schedule");
    ui.still();
    assert!(ui.has("calendar"), "the schedule did not open");
}

/// Scrolls the calendar back to its top: a drag may have run it on.
fn top(ui: &mut Ui) {
    let p = ui.at("calendar");
    ui.wheel(p, 5000.0);
}

/// The top of an hour's line, within one column or row.
fn line(ui: &Ui, within: &str, hour: i64) -> [f32; 4] {
    ui.find(within, &format!("hour-{}", hour * 60)).rect
}

/// A point on the day calendar just inside that hour, in one column.
fn hour_in(ui: &Ui, column: usize, hour: i64) -> Point {
    let r = line(ui, &format!("/day-{column}/"), hour);
    (r[0] + 100.0_f32.min(r[2] / 2.0), r[1] + 4.0)
}

pub(super) fn hour(ui: &Ui, h: i64) -> Point {
    hour_in(ui, 0, h)
}

pub(super) fn bookings(ui: &Ui) -> i64 {
    ui.one("SELECT count(*) FROM schedule_entries WHERE removed_at IS NULL").unwrap().parse().unwrap()
}

/// (ticket number, its assignee, whose calendar, day, start) of the newest entry.
fn latest(ui: &Ui) -> Vec<String> {
    ui.rows("SELECT t.number, t.assignee_id, e.tech_id, strftime('%Y-%m-%d', e.start_at, 'unixepoch', 'localtime'), strftime('%H:%M', e.start_at, 'unixepoch', 'localtime') FROM schedule_entries e JOIN tickets t ON t.id = e.ticket_id ORDER BY e.id DESC LIMIT 1").remove(0)
}

/// Drags, and returns the ticket number and time booked, or None when nothing was.
fn booked_by(ui: &mut Ui, source: Point, target: Point) -> Option<(String, String)> {
    top(ui);
    let before = bookings(ui);
    ui.drag(source, target);
    if bookings(ui) != before + 1 {
        return None;
    }
    let l = latest(ui);
    Some((l[0].clone(), l[4].clone()))
}

/// The first ticket card of the side list or drawer, or the first row of the table.
fn first(ui: &Ui, list: &str) -> Point {
    centre(&ui.find(list, "u*"))
}

const SIDE: &str = "/side-list/cards/";
const TABLE: &str = "/table/rows/";
const DRAWER: &str = "/drawer/cards/";

fn assignee_of(ui: &Ui, number: &str) -> String {
    ui.one(&format!("SELECT assignee_id FROM tickets WHERE number = {number}")).unwrap()
}

/// An open ticket nothing is booked for, to search for. An unassigned one is taken by whoever
/// books it, which its team may not allow Robin.
fn free_ticket(ui: &Ui, unassigned: bool) -> String {
    let mine = if unassigned {
        " AND assignee_id IS NULL AND (team_id IS NULL OR team_id IN (SELECT m.team_id FROM team_members m JOIN techs u ON u.id = m.tech_id WHERE u.username = 'robin'))"
    } else {
        ""
    };
    ui.one(&format!("SELECT number FROM tickets t WHERE status NOT IN ('resolved', 'closed') AND NOT EXISTS (SELECT 1 FROM schedule_entries s WHERE s.ticket_id = t.id AND s.removed_at IS NULL){mine} ORDER BY number DESC LIMIT 1")).unwrap()
}

/// Types the ticket's reference into the unscheduled search.
fn search(ui: &mut Ui, number: &str) {
    ui.click("unscheduled-search");
    ui.type_text(&format!("t-{:06}", number.parse::<i64>().unwrap()));
    ui.still();
}

fn clear_search(ui: &mut Ui) {
    ui.click("unscheduled-search");
    ui.press(Key::Escape);
    ui.still();
}

fn tech_id(ui: &Ui, username: &str) -> String {
    ui.one(&format!("SELECT id FROM techs WHERE username = '{username}'")).unwrap()
}

/// The date `offset` days from today.
fn day_of(ui: &Ui, offset: i64) -> String {
    ui.one(&format!("SELECT date('now', 'localtime', '{offset:+} days')")).unwrap()
}

/// Monday is 0.
fn weekday(ui: &Ui, offset: i64) -> i64 {
    let sunday_first: i64 = ui.one(&format!("SELECT strftime('%w', 'now', 'localtime', '{offset:+} days')")).unwrap().parse().unwrap();
    (sunday_first + 6) % 7
}

#[test]
fn a_ticket_is_booked_by_dragging_it_onto_the_calendar() {
    let mut ui = schedule("robin");
    let before = bookings(&ui);
    let (from, to) = (first(&ui, SIDE), hour(&ui, 10));
    ui.drag(from, to);
    let after = bookings(&ui);
    ui.check("dragging a ticket onto the calendar books it", after == before + 1, (before, after));
    let newest = ui.rows("SELECT strftime('%H:%M', start_at, 'unixepoch', 'localtime'), end_at - start_at FROM schedule_entries ORDER BY id DESC LIMIT 1").remove(0);
    ui.check("it is booked at 10:00 for an hour", newest == ["10:00", "3600"], &newest);
    ui.finish();
}

#[test]
fn the_unscheduled_tickets_are_shown_three_ways() {
    let mut ui = schedule("robin");
    let robin = tech_id(&ui, "robin");

    let theirs = free_ticket(&ui, true);
    search(&mut ui, &theirs);
    let (from, to) = (first(&ui, SIDE), hour(&ui, 11));
    let got = booked_by(&mut ui, from, to);
    ui.check("side list: search narrows it, and the found ticket is dragged to 11:00", got == Some((theirs.clone(), "11:00".into())), &got);
    let whose = assignee_of(&ui, &theirs);
    ui.check("an unassigned ticket booked becomes theirs", whose == robin, &whose);
    clear_search(&mut ui);

    ui.click("who-unassigned");
    ui.still();
    let free: Vec<String> = ui.rows("SELECT number FROM tickets WHERE assignee_id IS NULL").into_iter().map(|mut r| r.remove(0)).collect();
    let (from, to) = (first(&ui, SIDE), hour(&ui, 16));
    let got = booked_by(&mut ui, from, to);
    ui.check("Unassigned lists only unassigned tickets", got.as_ref().is_some_and(|g| free.contains(&g.0)), &got);
    ui.click("who-all");
    ui.still();

    let card = first(&ui, SIDE);
    ui.click("hide-unscheduled");
    ui.still();
    let to = hour(&ui, 17);
    let got = booked_by(&mut ui, card, to);
    ui.check("Hide puts the list away", got.is_none() && ui.all(SIDE, "u*").is_empty(), &got);
    ui.click("show-unscheduled");
    ui.still();
    let (from, to) = (first(&ui, SIDE), hour(&ui, 17));
    let got = booked_by(&mut ui, from, to);
    ui.check("the Unscheduled button brings it back", got.as_ref().is_some_and(|g| g.1 == "17:00"), &got);

    ui.click("layout-table");
    ui.still();
    let saved = ui.kept("rune-ui.json");
    ui.check("Table is remembered", saved.contains("\"table\""), &saved);
    let tabled = free_ticket(&ui, false);
    search(&mut ui, &tabled);
    let (from, to) = (first(&ui, TABLE), hour(&ui, 6));
    let got = booked_by(&mut ui, from, to);
    ui.check("table: a searched ticket is dragged to 06:00", got == Some((tabled, "06:00".into())), &got);
    clear_search(&mut ui);
    ui.click("sort-0");
    ui.still();
    let (from, to) = (first(&ui, TABLE), hour(&ui, 7));
    let low = booked_by(&mut ui, from, to);
    ui.click("sort-0");
    ui.still();
    let (from, to) = (first(&ui, TABLE), hour(&ui, 8));
    let high = booked_by(&mut ui, from, to);
    let number = |x: &Option<(String, String)>| x.as_ref().map(|g| g.0.parse::<i64>().unwrap());
    ui.check("table: the Ticket column sorts both ways", low.is_some() && high.is_some() && number(&low) < number(&high), (&low, &high));
    let row = first(&ui, TABLE);
    let grip = centre(&ui.find("/table/", "grip"));
    ui.drag(grip, (grip.0, grip.1 - 100.0));
    let to = hour(&ui, 9);
    let got = booked_by(&mut ui, (row.0, row.1 - 100.0), to);
    ui.check("table: its top edge makes it taller", got.as_ref().is_some_and(|g| g.1 == "09:00"), &got);

    ui.click("layout-drawer");
    ui.still();
    let saved = ui.kept("rune-ui.json");
    ui.check("Drawer is remembered", saved.contains("\"drawer\""), &saved);
    let drawn = free_ticket(&ui, false);
    search(&mut ui, &drawn);
    let (from, to) = (first(&ui, DRAWER), hour(&ui, 18));
    let got = booked_by(&mut ui, from, to);
    ui.check("drawer: a searched ticket is dragged onto the calendar beside it", got == Some((drawn, "18:00".into())), &got);
    clear_search(&mut ui);
    let card = first(&ui, DRAWER);
    ui.click("hide-unscheduled");
    ui.still();
    let to = hour(&ui, 19);
    let got = booked_by(&mut ui, card, to);
    ui.check("Close puts the drawer away", got.is_none() && !ui.has("drawer"), &got);

    // A new run keeps the layout; the drawer stays shut until it is asked for.
    ui.restart("robin");
    open(&mut ui);
    let to = hour(&ui, 19);
    let got = booked_by(&mut ui, card, to);
    let kept = ui.rt.state.schedule.layout;
    ui.check("after a restart the drawer is still the layout, and shut", got.is_none() && kept == crate::schedule::Layout::Drawer && !ui.has("drawer"), (&got, kept));
    ui.click("show-unscheduled");
    ui.still();
    let (from, to) = (first(&ui, DRAWER), hour(&ui, 19));
    let got = booked_by(&mut ui, from, to);
    ui.check("and opens when asked", got.as_ref().is_some_and(|g| g.1 == "19:00"), &got);
    ui.finish();
}

/// Drags, and returns whose calendar, which day and what time was booked.
fn landed(ui: &mut Ui, target: impl Fn(&Ui) -> Point) -> Option<(String, String, String)> {
    ui.still();
    let (from, to) = (first(ui, SIDE), target(ui));
    booked_by(ui, from, to)?;
    let mut l = latest(ui);
    Some((l.remove(2), l.remove(2), l.remove(2)))
}

/// The nth choice of a drop-down.
fn option(ui: &mut Ui, pick: &str, n: usize) {
    ui.click(pick);
    ui.still();
    ui.click(&format!("opt-{n}"));
    ui.still();
}

#[test]
fn a_drag_books_the_day_week_or_person_shown() {
    let mut ui = schedule("robin");
    let (robin, avery, jamie) = (tech_id(&ui, "robin"), tech_id(&ui, "avery"), tech_id(&ui, "jamie"));
    let want = |who: &String, day: String, time: &str| Some((who.clone(), day, time.to_string()));

    ui.click("later");
    let got = landed(&mut ui, |u| hour(u, 10));
    let day = day_of(&ui, 1);
    ui.check("Later shows tomorrow, and a drag books it", got == want(&robin, day, "10:00"), &got);
    ui.click("earlier");
    ui.click("earlier");
    let got = landed(&mut ui, |u| hour(u, 10));
    let day = day_of(&ui, -1);
    ui.check("Earlier twice shows yesterday", got == want(&robin, day, "10:00"), &got);
    ui.click("today");
    let got = landed(&mut ui, |u| hour(u, 13));
    let day = day_of(&ui, 0);
    ui.check("Today comes back", got == want(&robin, day, "13:00"), &got);

    ui.click("view-week");
    let monday = -weekday(&ui, 0);
    let got = landed(&mut ui, |u| hour_in(u, 3, 9));
    let day = day_of(&ui, monday + 3);
    ui.check("Week: a ticket dropped on Thursday is booked then", got == want(&robin, day, "09:00"), &got);
    ui.click("later");
    let got = landed(&mut ui, |u| hour_in(u, 0, 11));
    let day = day_of(&ui, monday + 7);
    ui.check("Week: Later moves seven days", got == want(&robin, day, "11:00"), &got);
    ui.click("earlier");
    ui.click("view-day");

    option(&mut ui, "pick-sched-tech", 1);
    let got = landed(&mut ui, |u| hour(u, 14));
    let day = day_of(&ui, 0);
    ui.check("another person's day: the booking is theirs", got == want(&jamie, day, "14:00"), &got);
    let hours = format!("SELECT calendar_id FROM tech_hours WHERE tech_id = {jamie}");
    option(&mut ui, "pick-sched-hours", 1);
    let chosen = ui.rows(&hours);
    ui.check("their working hours are chosen", chosen.len() == 1 && chosen[0][0] != "null", &chosen);
    option(&mut ui, "pick-sched-hours", 0);
    let chosen = ui.rows(&hours);
    ui.check("and put back to the default", chosen.is_empty(), &chosen);
    option(&mut ui, "pick-sched-tech", 2);

    ui.click("view-people");
    let got = landed(&mut ui, |u| {
        let row = format!("/row-{avery}/");
        let nine = line(u, &row, 9);
        (nine[0] + 10.0, nine[1] + nine[3] / 2.0)
    });
    let day = day_of(&ui, 0);
    ui.check("People: a ticket dropped on a person's row at 09:00 is theirs then", got == want(&avery, day, "09:00"), &got);
    ui.finish();
}

/// (id, whose, ticket number, title, day, start, end) of the newest live entry that fits.
#[derive(Debug)]
struct Booked {
    id: String,
    tech: String,
    number: String,
    title: String,
    day: String,
    start: String,
    end: String,
}

fn entry(ui: &Ui, which: &str) -> Option<Booked> {
    let hm = |c: &str, f: &str| format!("strftime('{f}', e.{c}, 'unixepoch', 'localtime')");
    let sql = format!(
        "SELECT e.id, e.tech_id, t.number, e.title, {}, {}, {} FROM schedule_entries e LEFT JOIN tickets t ON t.id = e.ticket_id WHERE e.removed_at IS NULL AND {which} ORDER BY e.id DESC LIMIT 1",
        hm("start_at", "%Y-%m-%d"), hm("start_at", "%H:%M"), hm("end_at", "%H:%M"),
    );
    ui.rows(&sql).into_iter().next().map(|r| {
        let mut r = r.into_iter();
        let mut next = || r.next().unwrap();
        Booked { id: next(), tech: next(), number: next(), title: next(), day: next(), start: next(), end: next() }
    })
}

fn one(ui: &Ui, id: &str) -> Option<Booked> {
    entry(ui, &format!("e.id = {id}"))
}

/// Somewhere on a day block to take hold of it.
fn hold(ui: &Ui, key: &str) -> Point {
    let r = ui.find("", key).rect;
    (r[0] + r[2] / 2.0, r[1] + 19.0)
}

/// Drags a block or its edge, then goes back to the top of the calendar.
fn pull(ui: &mut Ui, a: Point, b: Point) {
    ui.drag(a, b);
    top(ui);
}

/// A day well clear of what the other checks booked, moved past a weekend.
fn far(ui: &Ui) -> i64 {
    (10..13).find(|&n| weekday(ui, n) < 5).unwrap()
}

fn far_day(ui: &mut Ui, far: i64) {
    ui.click("today");
    for _ in 0..far {
        ui.click("later");
    }
    ui.still();
}

/// The bottom edge of a day block, which drags.
fn foot(ui: &Ui, id: &str) -> Point {
    centre(&ui.find(&format!("/e{id}-0/"), "resize"))
}

#[test]
fn entries_are_added_changed_dragged_and_removed() {
    let mut ui = schedule("robin");
    let (robin, avery) = (tech_id(&ui, "robin"), tech_id(&ui, "avery"));
    let far = far(&ui);
    let day = day_of(&ui, far);
    far_day(&mut ui, far);

    ui.click("new-entry");
    ui.retype("entry-title", "cabinet tidy");
    ui.click("save-entry");
    let made = entry(&ui, "1=1").expect("an entry");
    ui.check("New entry adds it", (made.tech == robin, made.title.as_str(), made.day == day, made.start.as_str(), made.end.as_str()) == (true, "cabinet tidy", true, "09:00", "10:00"), &made);
    let id = made.id;

    ui.still();
    ui.click_at(hold(&ui, &format!("e{id}-0"))); // its block
    ui.retype("entry-end", &format!("{day} 08:00"));
    ui.click("save-entry");
    let got = one(&ui, &id).unwrap();
    ui.check("an end before the start is refused, and nothing changes", got.end == "10:00", &got);
    ui.retype("entry-end", &format!("{day} 11:30"));
    ui.retype("entry-title", "cabinet and patch panel");
    ui.click("save-entry");
    let got = one(&ui, &id).unwrap();
    ui.check("a change is saved", (got.title.as_str(), got.start.as_str(), got.end.as_str()) == ("cabinet and patch panel", "09:00", "11:30"), &got);

    top(&mut ui);
    let (a, b) = (hold(&ui, &format!("e{id}-0")), hour(&ui, 13));
    pull(&mut ui, a, b);
    let got = one(&ui, &id).unwrap();
    ui.check("dragging the block moves it, the same length", (got.start.as_str(), got.end.as_str()) == ("13:00", "15:30"), &got);

    let an_hour = line(&ui, "/day-0/", 8)[1] - line(&ui, "/day-0/", 7)[1];
    let a = foot(&ui, &id);
    pull(&mut ui, a, (a.0, a.1 + an_hour));
    let got = one(&ui, &id).unwrap();
    ui.check("dragging its bottom edge makes it an hour longer", (got.start.as_str(), got.end.as_str()) == ("13:00", "16:30"), &got);
    let a = foot(&ui, &id);
    pull(&mut ui, a, (a.0, a.1 - 1.5 * an_hour));
    let got = one(&ui, &id).unwrap();
    ui.check("and shorter again", (got.start.as_str(), got.end.as_str()) == ("13:00", "15:00"), &got);

    let empty = hour(&ui, 7);
    ui.double_click_at(empty);
    ui.retype("entry-title", "double click");
    ui.click("save-entry");
    let got = entry(&ui, "1=1").unwrap();
    ui.check("a double click on an empty time starts an entry there", got.id != id && (got.start.as_str(), got.day.as_str()) == ("07:00", day.as_str()), &got);

    let book = free_ticket(&ui, false);
    search(&mut ui, &book);
    // A form for a ticket would save as it stands, so these show that it really was put away.
    let before = bookings(&ui);
    let book_button = |u: &Ui| centre(&u.find(SIDE, "book"));
    ui.click_at(book_button(&ui));
    let save = ui.at("save-entry");
    ui.press(Key::Escape);
    ui.still();
    ui.click_at(save);
    let after = bookings(&ui);
    ui.check("Escape closes the form", after == before, (before, after));
    ui.click_at(book_button(&ui));
    let save = ui.at("save-entry");
    ui.click("close-entry");
    ui.still();
    ui.click_at(save);
    let after = bookings(&ui);
    ui.check("Close closes the form", after == before, (before, after));
    ui.click_at(book_button(&ui));
    ui.click("save-entry");
    let got = entry(&ui, "1=1").unwrap();
    ui.check("Book on a ticket opens the form for it, and adds it", (got.number.as_str(), got.day.as_str(), got.start.as_str()) == (book.as_str(), day.as_str(), "09:00"), &got);
    clear_search(&mut ui);

    // A ticket dropped on top of another booking is a clash: shown, not refused.
    top(&mut ui);
    let before = bookings(&ui);
    let (from, to) = (first(&ui, SIDE), hour(&ui, 13));
    pull(&mut ui, from, to);
    let after = bookings(&ui);
    ui.check("a clashing booking is still made", after == before + 1, (before, after));

    ui.click("view-week");
    ui.still();
    let today = weekday(&ui, 0);
    let monday = far - (today + far).rem_euclid(7);
    let column = (today + far).rem_euclid(7);
    let other: i64 = if column != 1 { 1 } else { 2 };
    let solo = entry(&ui, "e.title = 'double click'").unwrap(); // at 07:00
    top(&mut ui);
    let (a, b) = (hold(&ui, &format!("e{}-{column}", solo.id)), hour_in(&ui, other as usize, 8));
    pull(&mut ui, a, b);
    let got = one(&ui, &solo.id).unwrap();
    ui.check("Week: a block dragged to another day moves there", (got.day.as_str(), got.start.as_str()) == (day_of(&ui, monday + other).as_str(), "08:00"), &got);

    ui.click("view-people");
    ui.still();
    let which = format!("t.number = {book}");
    let mine = entry(&ui, &which).unwrap().id;
    let at = ui.find("", &format!("e{mine}")).rect; // its block on the board
    let avery_row = line(&ui, &format!("/row-{avery}/"), 11);
    pull(&mut ui, (at[0] + 30.0, at[1] + at[3] / 2.0), (avery_row[0] + 10.0, avery_row[1] + avery_row[3] / 2.0));
    let got = entry(&ui, &which).unwrap();
    ui.check("People: a block dragged to another person's row is theirs, at that time", (got.tech.as_str(), got.day.as_str(), got.start.as_str()) == (avery.as_str(), day.as_str(), "11:00"), &got);
    let an_hour = line(&ui, &format!("/row-{avery}/"), 12)[0] - line(&ui, &format!("/row-{avery}/"), 11)[0];
    let edge = centre(&ui.find(&format!("/row-{avery}/e{mine}/"), "resize"));
    pull(&mut ui, edge, (edge.0 + an_hour, edge.1));
    let got = entry(&ui, &which).unwrap();
    ui.check("People: dragging its right edge makes it longer", (got.start.as_str(), got.end.as_str()) == ("11:00", "13:00"), &got);
    ui.click("view-day");

    // Removing: only somebody who may.
    far_day(&mut ui, far);
    top(&mut ui);
    ui.click_at(hold(&ui, &format!("e{id}-0")));
    assert!(ui.has("save-entry"), "the entry's form did not open");
    let shown = ui.has("remove-entry");
    let left = one(&ui, &id);
    ui.check("a technician has no Remove", !shown && left.is_some(), (shown, &left));
    ui.restart("avery");
    open(&mut ui);
    option(&mut ui, "pick-sched-tech", 2);
    far_day(&mut ui, far);
    top(&mut ui);
    ui.click_at(hold(&ui, &format!("e{id}-0")));
    let before = bookings(&ui);
    ui.click("remove-entry");
    let (gone, after) = (one(&ui, &id).is_none(), bookings(&ui));
    ui.check("Remove entry removes it", gone && after == before - 1, (before, after));
    ui.finish();
}
