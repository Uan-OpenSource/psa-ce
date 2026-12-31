//! #47: every dashboard figure equals the count or sum of the list it opens.

use super::*;

const NOW: Ts = 1_797_244_680;

fn total(d: &Desk, f: TicketFilter) -> i64 {
    d.list_tickets(&f, Sort::default(), 0, 1, NOW).unwrap().total
}

fn set(s: TicketSet) -> TicketFilter {
    TicketFilter { set: Some(s), ..Default::default() }
}

fn sample() -> Desk {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(2000, NOW).unwrap();
    d
}

#[test]
fn today_figures_match_their_lists() {
    let mut d = sample();
    let me = 2;
    let tid = d.list_tickets(&TicketFilter { assignee: Some(Some(me)), ..Default::default() }, Sort::default(), 0, 1, NOW).unwrap().rows[0].id;
    d.log_time(tid, me, 30, None, "today", Some(1), NOW - 60).unwrap();
    d.start_timer(tid, me, Some(1), NOW - 600).unwrap();
    let x = d.dashboard_today(me, NOW).unwrap();
    let mine = TicketFilter { assignee: Some(Some(me)), ..Default::default() };
    assert!(x.my_open > 0);
    assert_eq!(x.my_open, total(&d, mine.clone()));
    assert_eq!(x.my_breached, total(&d, TicketFilter { set: Some(TicketSet::Breached), ..mine.clone() }));
    assert_eq!(x.my_due_soon, total(&d, TicketFilter { set: Some(TicketSet::DueSoon), ..mine.clone() }));
    assert_eq!(x.new_unassigned, total(&d, set(TicketSet::NewUnassigned)));
    assert!(x.new_unassigned > 0);
    // The short list is the head of the same list, overdue and soonest first.
    let head = d.list_tickets(&mine, Sort { column: SortColumn::Sla, descending: false }, 0, 5, NOW).unwrap().rows;
    assert_eq!(x.my_top, head);
    assert!(x.my_breached == 0 || x.my_top[0].overdue, "overdue first");
    // Hours: the sum of the time list.
    let today: i64 = d.time_list(me, x.day_start, NOW).unwrap().iter().map(|r| r.minutes).sum();
    let week: i64 = d.time_list(me, x.week_start, NOW).unwrap().iter().map(|r| r.minutes).sum();
    assert_eq!((x.minutes_today, x.minutes_week), (today, week));
    assert!(x.minutes_today >= 40, "30 logged and 10 on the timer: {}", x.minutes_today);
    assert!(x.week_start <= x.day_start && x.day_start <= NOW && NOW - x.day_start < 86_400);
    assert_eq!(x.timer.map(|t| t.0), Some(tid));
}

#[test]
fn health_figures_match_their_lists() {
    let d = sample();
    let x = d.dashboard_health(NOW).unwrap();
    let mut cells = 0;
    for b in &x.boards {
        for (i, p) in x.priorities.iter().enumerate() {
            let n = total(&d, TicketFilter { board_id: Some(b.board_id), priority_id: Some(p.id), ..Default::default() });
            assert_eq!(b.by_priority[i], n, "{} {:?}", b.board_name, p);
            cells += n;
        }
        assert_eq!(b.total, total(&d, TicketFilter { board_id: Some(b.board_id), ..Default::default() }), "{}", b.board_name);
    }
    assert_eq!(cells, d.counts(None, NOW).unwrap().active, "the grid covers every open ticket");
    assert_eq!(x.breached, total(&d, set(TicketSet::Breached)));
    assert_eq!(x.breached, d.counts(None, NOW).unwrap().overdue);
    assert_eq!(x.at_risk, total(&d, set(TicketSet::AtRisk)));
    assert_eq!(x.resolved_30, total(&d, set(TicketSet::Resolved30)));
    assert_eq!(x.met_30, total(&d, set(TicketSet::Met30)));
    assert_eq!(x.missed_30, total(&d, set(TicketSet::Missed30)));
    assert_eq!(x.met_30 + x.missed_30, x.resolved_30);
    assert_eq!(x.met_percent, percent(x.met_30, x.resolved_30));
    assert_eq!(x.waiting_on_us, total(&d, set(TicketSet::WaitingOnUs)));
    assert_eq!(x.uncharged, total(&d, set(TicketSet::Uncharged)), "#50: time not charged equals its list");
    assert!(x.uncharged > 0);
    let head = d.list_tickets(&set(TicketSet::WaitingOnUs), Sort { column: SortColumn::Waiting, descending: false }, 0, 5, NOW).unwrap().rows;
    assert_eq!(x.waiting_top.iter().map(|w| w.0.clone()).collect::<Vec<_>>(), head);
    assert!(x.waiting_top.windows(2).all(|w| w[0].1 <= w[1].1), "longest waiting first");
    // At risk and breached never overlap; every at-risk ticket is open.
    let risk = d.list_tickets(&set(TicketSet::AtRisk), Sort::default(), 0, 1000, NOW).unwrap().rows;
    assert!(risk.iter().all(|r| !r.overdue && r.status_kind.is_active()));
}

#[test]
fn at_risk_and_sla_met_follow_the_clocks() {
    let mut d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let c = d.add_client("Acme", "").unwrap();
    let t0 = NOW - 3 * 3600;
    let urgent = |d: &mut Desk, at: Ts, title: &str| {
        d.create_ticket(&NewTicket { client_id: c, title: title.into(), priority_id: Some(Priority::Urgent.builtin_id()), ..Default::default() }, Some(tech), at).unwrap()
    };
    // Response target 60 min (24/7): 45 min used is 75%, at risk; 5 min used is not.
    let risky = urgent(&mut d, NOW - 45 * 60, "Server down");
    let fresh = urgent(&mut d, NOW - 5 * 60, "Printer");
    // Answered in 10 minutes, resolved in two hours: met. Answered after two hours: missed.
    let met = urgent(&mut d, t0, "Met");
    d.move_status(met, Status::Open, Some(tech), t0 + 600).unwrap();
    d.resolve_and_close(met, Some(tech), "Fixed", t0 + 7200).unwrap();
    let late = urgent(&mut d, t0, "Late");
    d.resolve_and_close(late, Some(tech), "Fixed late", t0 + 7200).unwrap();
    let ids = |s| d.list_tickets(&set(s), Sort::default(), 0, 10, NOW).unwrap().rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
    assert_eq!(ids(TicketSet::AtRisk), vec![risky]);
    assert!(!ids(TicketSet::AtRisk).contains(&fresh));
    assert_eq!(ids(TicketSet::Met30), vec![met]);
    assert_eq!(ids(TicketSet::Missed30), vec![late]);
    let h = d.dashboard_health(NOW).unwrap();
    assert_eq!((h.at_risk, h.resolved_30, h.met_30, h.missed_30, h.met_percent), (1, 2, 1, 1, Some(50)));
    // Thirty days on, the finished tickets have left the window.
    let later = NOW + 31 * 86_400;
    assert_eq!(d.dashboard_health(later).unwrap().resolved_30, 0);
}

#[test]
fn money_figures_match_their_lists() {
    let d = sample();
    let x = d.dashboard_money(NOW).unwrap();
    let unbilled = d.unbilled_by_client(NOW).unwrap();
    assert_eq!(x.unbilled_minutes, unbilled.iter().map(|r| r.minutes).sum::<i64>());
    assert_eq!(x.unbilled_amount, unbilled.iter().map(|r| r.amount).sum::<Cents>());
    assert!(x.unbilled_amount > 0);
    let drafts = d.invoices(None, Some(InvoiceState::Draft)).unwrap();
    assert_eq!((x.drafts, x.drafts_total), (drafts.len() as i64, drafts.iter().map(|i| i.total).sum::<Cents>()));
    assert!(x.drafts > 0);
    assert_eq!(x.owed, d.ageing_by_client(NOW).unwrap().1);
    let paid = d.payments_this_month(NOW).unwrap();
    assert_eq!((x.paid_month, x.paid_month_count), (paid.iter().map(|p| p.amount).sum::<Cents>(), paid.len() as i64));
    let today = d.today(NOW).unwrap();
    assert!(paid.iter().all(|p| p.received_on.as_str() <= date_text(today).as_str() && p.received_on[..7] == date_text(today)[..7]));
    let mrr = d.recurring(NOW).unwrap();
    assert_eq!((x.mrr, x.mrr_contracts), (mrr.iter().map(|r| r.monthly).sum::<Cents>(), mrr.len() as i64));
    assert!(x.mrr > 0);
}

/// #59: each operations figure equals the list it opens; the averages are the averages of the
/// lists' own values; the stale setting moves the stale figure and its list together.
#[test]
fn operations_figures_match_their_lists() {
    let mut d = sample();
    // Something opened, updated and closed today, and a due date today and in two days.
    let t = d.create_ticket(&NewTicket { client_id: 1, title: "Today".into(), ..Default::default() }, None, NOW - 300).unwrap();
    d.move_status(t, Status::Open, None, NOW - 200).unwrap();
    d.resolve_and_close(t, None, "Done", NOW - 100).unwrap();
    let ids: Vec<Id> = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 3, NOW).unwrap().rows.iter().map(|r| r.id).collect();
    d.set_due(ids[0], Some(NOW + 600), NOW - 60).unwrap();
    d.set_due(ids[1], Some(NOW + 2 * 86_400), NOW - 60).unwrap();
    let h = d.dashboard_health(NOW).unwrap();
    for (fig, s) in [
        (h.opened_today, TicketSet::OpenedToday),
        (h.closed_today, TicketSet::ClosedToday),
        (h.updated_today, TicketSet::UpdatedToday),
        (h.due_today, TicketSet::DueToday),
        (h.due_date_soon, TicketSet::DueDateSoon),
        (h.stale, TicketSet::Stale),
        (h.responded_30, TicketSet::Responded30),
    ] {
        assert_eq!(fig, total(&d, set(s)), "{s:?}");
        assert!(fig > 0, "{s:?} has tickets in the sample");
    }
    // The averages come from the lists the figures open.
    let list_ids = |s: TicketSet| -> Vec<Id> { d.list_tickets(&set(s), Sort::default(), 0, 1000, NOW).unwrap().rows.iter().map(|r| r.id).collect() };
    let firsts: Vec<i64> = list_ids(TicketSet::Responded30).iter().map(|i| d.ticket(*i).unwrap()).map(|t| (t.first_response_at.unwrap() - t.created_at) / 60).collect();
    assert_eq!(h.avg_first_response_min, average(&firsts));
    let (_, done) = d.response_minutes(NOW).unwrap();
    let mut a: Vec<Id> = done.iter().map(|x| x.0).collect();
    let mut b = list_ids(TicketSet::Resolved30);
    a.sort();
    b.sort();
    assert_eq!(a, b, "time to resolve averages the resolved-in-30-days list");
    assert!(h.avg_resolve_min.is_some_and(|m| m > 0));
    // Tickets per active client: the active tickets over the clients that have any.
    let loads = d.active_client_loads().unwrap();
    assert_eq!(h.active_tickets, loads.iter().map(|l| l.active).sum::<i64>());
    assert_eq!(h.active_tickets, total(&d, TicketFilter::default()));
    assert_eq!(h.per_client_tenths, per_client_tenths(h.active_tickets, loads.len() as i64));
    // The stale setting.
    assert_eq!(d.stale_days().unwrap(), STALE_DAYS_DEFAULT);
    assert!(d.set_stale_days(0).unwrap_err().contains("1 to 90"));
    d.set_stale_days(30).unwrap();
    let later = d.dashboard_health(NOW).unwrap();
    assert!(later.stale < h.stale);
    assert_eq!(later.stale, total(&d, set(TicketSet::Stale)));
}

/// #65: the sample has no ticket open for hundreds of days, so "Waiting on us longest" looks
/// like a working help desk; every open ticket is at most a few weeks old.
#[test]
fn sample_open_tickets_are_weeks_not_years_old() {
    let d = sample();
    let oldest: i64 = d
        .conn
        .query_row("SELECT COALESCE(MAX(?1 - created_at), 0) FROM tickets WHERE status NOT IN ('resolved','closed')", [NOW], |r| r.get(0))
        .unwrap();
    assert!(oldest <= 35 * 86_400, "oldest open ticket is {} days old", oldest / 86_400);
    let h = d.dashboard_health(NOW).unwrap();
    assert!(!h.waiting_top.is_empty());
    assert!(h.waiting_top.iter().all(|(_, since)| NOW - since <= 35 * 86_400));
}
