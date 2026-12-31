//! The dashboard's figures (#47). Each is counted or summed here with its own query, and each
//! opens a list (the queue with a filter, or one of the lists below); `tests_dashboard.rs`
//! checks every figure equals the count or sum of the list it opens.

use super::{e, overdue_sql, Desk, R, NEXT_DUE_SQL};
use psa_core::*;
use rusqlite::{params, Transaction};

/// Layout 26 (#59): the dashboard's settings (after how many days without a change an active
/// ticket is stale).
pub(crate) fn layout26(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE ops_settings (
           id INTEGER PRIMARY KEY CHECK (id = 1),
           stale_days INTEGER NOT NULL DEFAULT 3 CHECK (stale_days BETWEEN 1 AND 90)
         );
         INSERT INTO ops_settings(id) VALUES (1);",
    )
}

/// When a ticket left the active statuses for the last time (resolved or closed).
pub(crate) const FINISHED_AT_SQL: &str = "(SELECT MAX(s.at) FROM status_changes s WHERE s.ticket_id=t.id AND s.to_status IN ('resolved','closed') AND s.from_status NOT IN ('resolved','closed'))";

/// When the ticket began waiting on us: its newest change to "waiting on us", or when it was made.
pub(crate) const WAITING_SINCE_SQL: &str = "(SELECT COALESCE(MAX(r.at), t.created_at) FROM reply_changes r WHERE r.ticket_id=t.id AND r.to_reply='waiting_on_us')";

const ACTIVE: &str = "t.status NOT IN ('resolved','closed')";

impl Desk {
    /// The SQL condition for a set of tickets (some sets are worked out from the clocks first).
    pub(crate) fn set_condition(&self, set: TicketSet, now: Ts) -> R<String> {
        Ok(match set {
            TicketSet::Breached => overdue_sql(now),
            TicketSet::DueSoon => format!("({NEXT_DUE_SQL}) BETWEEN {now} AND {}", now + DUE_SOON_SECS),
            TicketSet::NewUnassigned => "(t.status='new' AND t.assignee_id IS NULL)".into(),
            TicketSet::WaitingOnUs => "t.reply='waiting_on_us'".into(),
            TicketSet::Uncharged => {
                let ids = self.uncharged_ticket_ids(now)?;
                if ids.is_empty() {
                    "0".into()
                } else {
                    format!("t.id IN ({})", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))
                }
            }
            TicketSet::OpenedToday => format!("t.created_at >= {}", self.today_bounds(now)?.0),
            TicketSet::ClosedToday => format!("t.status IN ('resolved','closed') AND {FINISHED_AT_SQL} >= {}", self.today_bounds(now)?.0),
            TicketSet::UpdatedToday => format!("t.updated_at >= {}", self.today_bounds(now)?.0),
            TicketSet::DueToday => {
                let (a, b) = self.today_bounds(now)?;
                format!("(t.due_at >= {a} AND t.due_at < {b})")
            }
            TicketSet::DueDateSoon => format!("(t.due_at >= {now} AND t.due_at < {})", now + DUE_DATE_SOON_DAYS * 86_400),
            TicketSet::Stale => format!("t.updated_at < {}", now - self.stale_days()? * 86_400),
            TicketSet::Responded30 => format!("(t.first_response_at IS NOT NULL AND t.created_at >= {})", now - SLA_WINDOW_DAYS * 86_400),
            TicketSet::AtRisk | TicketSet::Resolved30 | TicketSet::Met30 | TicketSet::Missed30 => {
                let ids = self.clock_set_ids(set, now)?;
                if ids.is_empty() {
                    "0".into()
                } else {
                    format!("t.id IN ({})", ids.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(","))
                }
            }
        })
    }

    fn tickets_where(&self, cond: &str) -> R<Vec<Ticket>> {
        let mut st = self.conn.prepare(&format!("SELECT * FROM tickets t WHERE {cond}")).map_err(e)?;
        let v = st.query_map([], super::ticket_from_row).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Ticket ids of a set decided by the SLA clocks: at risk now, or finished in the window and
    /// whether both targets were met.
    pub(crate) fn clock_set_ids(&self, set: TicketSet, now: Ts) -> R<Vec<Id>> {
        let (cond, keep): (String, fn(&SlaClocks) -> bool) = match set {
            TicketSet::AtRisk => (
                format!("{ACTIVE} AND (t.response_due_at IS NOT NULL OR t.resolution_due_at IS NOT NULL) AND NOT {}", overdue_sql(now)),
                ticket_at_risk,
            ),
            TicketSet::Resolved30 | TicketSet::Met30 | TicketSet::Missed30 => {
                let cond = format!("t.status IN ('resolved','closed') AND {FINISHED_AT_SQL} >= {}", now - SLA_WINDOW_DAYS * 86_400);
                let keep: fn(&SlaClocks) -> bool = match set {
                    TicketSet::Met30 => ticket_met_sla,
                    TicketSet::Missed30 => |c| !ticket_met_sla(c),
                    _ => |_| true,
                };
                (cond, keep)
            }
            _ => return Err("That set is not worked out from the clocks.".into()),
        };
        let mut ids = vec![];
        for t in self.tickets_where(&cond)? {
            let (_, _, clocks) = super::ticket_clocks(&self.conn, &t, now).map_err(e)?;
            if keep(&clocks) {
                ids.push(t.id);
            }
        }
        Ok(ids)
    }

    fn count(&self, cond: &str) -> R<i64> {
        self.conn.query_row(&format!("SELECT COUNT(*) FROM tickets t WHERE {cond}"), [], |r| r.get(0)).map_err(e)
    }

    /// Today's start and tomorrow's (billing time zone).
    fn today_bounds(&self, now: Ts) -> R<(Ts, Ts)> {
        let zone = self.billing_zone()?;
        let today = self.today(now)?;
        Ok((day_start(&zone, today), day_start(&zone, today.succ_opt().unwrap_or(today))))
    }

    /// After how many days without a change an active ticket is stale (#59).
    pub fn stale_days(&self) -> R<i64> {
        self.conn.query_row("SELECT stale_days FROM ops_settings WHERE id=1", [], |r| r.get(0)).map_err(e)
    }

    pub fn set_stale_days(&mut self, days: i64) -> R<()> {
        validate_stale_days(days)?;
        self.conn.execute("UPDATE ops_settings SET stale_days=?1 WHERE id=1", [days]).map_err(e)?;
        Ok(())
    }

    /// How many tickets a set holds, with the same status rule as the queue it opens.
    pub(crate) fn set_count(&self, set: TicketSet, now: Ts) -> R<i64> {
        let base = if set.any_status() {
            "1=1"
        } else if set.finished() {
            "t.status IN ('resolved','closed')"
        } else {
            ACTIVE
        };
        self.count(&format!("{base} AND {}", self.set_condition(set, now)?))
    }

    /// Clients with active tickets and how many, most first (the list behind tickets per active
    /// client, #59).
    pub fn active_client_loads(&self) -> R<Vec<ClientLoad>> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT t.client_id, c.name, COUNT(*) FROM tickets t JOIN clients c ON c.id = t.client_id WHERE {ACTIVE} GROUP BY t.client_id ORDER BY 3 DESC, c.name COLLATE NOCASE"))
            .map_err(e)?;
        let v = st.query_map([], |r| Ok(ClientLoad { client_id: r.get(0)?, client: r.get(1)?, active: r.get(2)? })).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v)
    }

    /// Minutes from made to first response of the tickets in Responded30, and from made to
    /// finished of those resolved in the last 30 days, by ticket id.
    pub fn response_minutes(&self, now: Ts) -> R<(Vec<(Id, i64)>, Vec<(Id, i64)>)> {
        let q = |sql: String| -> R<Vec<(Id, i64)>> {
            let mut st = self.conn.prepare(&sql).map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
            Ok(v)
        };
        let first = q(format!("SELECT t.id, (t.first_response_at - t.created_at) / 60 FROM tickets t WHERE {}", self.set_condition(TicketSet::Responded30, now)?))?;
        let resolved = self.clock_set_ids(TicketSet::Resolved30, now)?;
        let ids = if resolved.is_empty() { "0".to_string() } else { resolved.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",") };
        let done = q(format!("SELECT t.id, ({FINISHED_AT_SQL} - t.created_at) / 60 FROM tickets t WHERE t.id IN ({ids})"))?;
        Ok((first, done))
    }

    fn day_bounds(&self, now: Ts) -> R<(Ts, Ts)> {
        let zone = self.billing_zone()?;
        let today = self.today(now)?;
        Ok((day_start(&zone, today), day_start(&zone, week_start(today))))
    }

    /// Today: the signed-in person's open tickets, timer and hours, and new unassigned tickets.
    pub fn dashboard_today(&self, me: Id, now: Ts) -> R<TodayFigures> {
        let mine = format!("{ACTIVE} AND t.assignee_id={me}");
        let (day, week) = self.day_bounds(now)?;
        let top = self.list_tickets(
            &TicketFilter { assignee: Some(Some(me)), ..Default::default() },
            Sort { column: SortColumn::Sla, descending: false },
            0,
            DASH_TOP as i64,
            now,
        )?;
        let timer = match self.running_timer(me)? {
            Some(x) => Some((x.ticket_id, self.reference(self.ticket(x.ticket_id)?.number), x.started_at)),
            None => None,
        };
        let minutes = |from: Ts| -> R<i64> {
            self.conn
                .query_row(
                    "SELECT COALESCE(SUM((COALESCE(ended_at, ?3) - started_at + 59) / 60), 0) FROM time_entries WHERE tech_id=?1 AND started_at >= ?2",
                    params![me, from, now],
                    |r| r.get(0),
                )
                .map_err(e)
        };
        Ok(TodayFigures {
            my_open: self.count(&mine)?,
            my_breached: self.count(&format!("{mine} AND {}", overdue_sql(now)))?,
            my_due_soon: self.count(&format!("{mine} AND {}", self.set_condition(TicketSet::DueSoon, now)?))?,
            my_top: top.rows,
            timer,
            minutes_today: minutes(day)?,
            minutes_week: minutes(week)?,
            day_start: day,
            week_start: week,
            new_unassigned: self.count(&format!("{ACTIVE} AND {}", self.set_condition(TicketSet::NewUnassigned, now)?))?,
        })
    }

    /// Service health: open tickets by board and priority, SLA at risk and breached, SLA met over
    /// the last 30 days, and who has waited on us longest.
    pub fn dashboard_health(&self, now: Ts) -> R<HealthFigures> {
        // The columns are the active priorities, most urgent first; a retired one with open
        // tickets still gets its column until they are done.
        let in_use: Vec<Id> = {
            let mut st = self.conn.prepare(&format!("SELECT DISTINCT t.priority_id FROM tickets t WHERE {ACTIVE}")).map_err(e)?;
            let v = st.query_map([], |r| r.get(0)).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
            v
        };
        let shown: Vec<PriorityDef> = self.priority_defs()?.into_iter().filter(|p| !p.retired || in_use.contains(&p.id)).collect();
        let mut boards: Vec<BoardLoad> = self
            .boards()?
            .into_iter()
            .filter(|b| !b.retired)
            .map(|b| BoardLoad { board_id: b.id, board_name: b.name, by_priority: vec![0; shown.len()], total: 0 })
            .collect();
        let rows: Vec<(Id, String, Id, i64)> = {
            let mut st = self
                .conn
                .prepare(&format!("SELECT t.board_id, b.name, t.priority_id, COUNT(*) FROM tickets t JOIN boards b ON b.id=t.board_id WHERE {ACTIVE} GROUP BY t.board_id, t.priority_id"))
                .map_err(e)?;
            let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e)?.collect::<Result<_, _>>().map_err(e)?;
            v
        };
        for (bid, name, p, n) in rows {
            if !boards.iter().any(|b| b.board_id == bid) {
                boards.push(BoardLoad { board_id: bid, board_name: name, by_priority: vec![0; shown.len()], total: 0 });
            }
            let b = boards.iter_mut().find(|b| b.board_id == bid).unwrap();
            if let Some(i) = shown.iter().position(|x| x.id == p) {
                b.by_priority[i] += n;
            }
            b.total += n;
        }
        boards.sort_by(|a, b| a.board_name.to_lowercase().cmp(&b.board_name.to_lowercase()));
        let resolved = self.clock_set_ids(TicketSet::Resolved30, now)?.len() as i64;
        let (first, finished) = self.response_minutes(now)?;
        let loads = self.active_client_loads()?;
        let met = self.clock_set_ids(TicketSet::Met30, now)?.len() as i64;
        let waiting = self.list_tickets(
            &TicketFilter { set: Some(TicketSet::WaitingOnUs), ..Default::default() },
            Sort { column: SortColumn::Waiting, descending: false },
            0,
            DASH_TOP as i64,
            now,
        )?;
        let mut waiting_top = vec![];
        for r in waiting.rows {
            let since: Ts = self.conn.query_row(&format!("SELECT {WAITING_SINCE_SQL} FROM tickets t WHERE t.id=?1"), [r.id], |x| x.get(0)).map_err(e)?;
            waiting_top.push((r, since));
        }
        Ok(HealthFigures {
            priorities: shown,
            boards,
            at_risk: self.clock_set_ids(TicketSet::AtRisk, now)?.len() as i64,
            breached: self.count(&format!("{ACTIVE} AND {}", overdue_sql(now)))?,
            resolved_30: resolved,
            met_30: met,
            missed_30: resolved - met,
            met_percent: percent(met, resolved),
            waiting_on_us: self.count(&format!("{ACTIVE} AND t.reply='waiting_on_us'"))?,
            uncharged: self.uncharged_ticket_ids(now)?.len() as i64,
            waiting_top,
            opened_today: self.set_count(TicketSet::OpenedToday, now)?,
            closed_today: self.set_count(TicketSet::ClosedToday, now)?,
            updated_today: self.set_count(TicketSet::UpdatedToday, now)?,
            due_today: self.set_count(TicketSet::DueToday, now)?,
            due_date_soon: self.set_count(TicketSet::DueDateSoon, now)?,
            stale: self.set_count(TicketSet::Stale, now)?,
            stale_days: self.stale_days()?,
            responded_30: first.len() as i64,
            avg_first_response_min: average(&first.iter().map(|x| x.1).collect::<Vec<_>>()),
            avg_resolve_min: average(&finished.iter().map(|x| x.1).collect::<Vec<_>>()),
            active_clients: loads.len() as i64,
            active_tickets: loads.iter().map(|l| l.active).sum(),
            per_client_tenths: per_client_tenths(loads.iter().map(|l| l.active).sum(), loads.len() as i64),
        })
    }

    /// Money: unbilled time, drafts to finalize, money owed by age, paid this month, and the
    /// monthly recurring revenue of the contracts active today.
    pub fn dashboard_money(&self, now: Ts) -> R<MoneyFigures> {
        let (mut minutes, mut amount) = (0, 0);
        for c in self.list_clients("")? {
            let s = summarize_unbilled(&self.unbilled_time(c.id, now)?);
            minutes += s.minutes;
            amount += s.amount;
        }
        let drafts: (i64, Cents) = self
            .conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM((SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines l WHERE l.invoice_id = i.id)), 0) FROM invoices i WHERE i.state='draft'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(e)?;
        let today = self.today(now)?;
        let paid: (i64, Cents) = self
            .conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(a.amount), 0) FROM payments p JOIN payment_allocations a ON a.payment_id=p.id WHERE p.received_on >= ?1 AND p.received_on <= ?2",
                params![date_text(month_start(today)), date_text(today)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(e)?;
        // The same list the figure opens (contract fees, usage estimates and products, #33).
        let active = self.recurring(now)?;
        let overdue = self.overdue_invoices(None, now)?;
        Ok(MoneyFigures {
            overdue: overdue.iter().map(|i| i.owed()).sum(),
            overdue_invoices: overdue.len() as i64,
            unbilled_minutes: minutes,
            unbilled_amount: amount,
            drafts: drafts.0,
            drafts_total: drafts.1,
            owed: self.ageing_by_client(now)?.1,
            paid_month: paid.1,
            paid_month_count: paid.0,
            mrr: active.iter().map(|r| r.monthly).sum(),
            mrr_contracts: active.len() as i64,
            renewals: self.upcoming_renewals(now)?.len() as i64,
        })
    }

    /// The person's time entries that started at or after `from`, newest first.
    pub fn time_list(&self, tech_id: Id, from: Ts, now: Ts) -> R<Vec<TimeRow>> {
        let types = self.work_types()?;
        let mut st = self
            .conn
            .prepare(
                "SELECT x.id, x.ticket_id, t.number, t.title, x.started_at, x.ended_at, x.billable, x.work_type_id
                 FROM time_entries x JOIN tickets t ON t.id=x.ticket_id WHERE x.tech_id=?1 AND x.started_at >= ?2 ORDER BY x.started_at DESC, x.id DESC",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![tech_id, from], |r| {
                Ok((r.get::<_, Id>(0)?, r.get::<_, Id>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, Ts>(4)?, r.get::<_, Option<Ts>>(5)?, r.get::<_, bool>(6)?, r.get::<_, Option<Id>>(7)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(id, ticket_id, number, title, start, end, billable, wt)| TimeRow {
                id,
                ticket_id,
                reference: self.reference(number),
                title,
                started_at: start,
                minutes: (end.unwrap_or(now) - start + 59) / 60,
                billable,
                work_type: wt.and_then(|w| types.iter().find(|x| x.id == w).map(|x| x.name.clone())),
                running: end.is_none(),
            })
            .collect())
    }

    /// Unbilled work by client, largest amount first (clients with none left out).
    pub fn unbilled_by_client(&self, now: Ts) -> R<Vec<UnbilledByClient>> {
        let mut v = vec![];
        for c in self.list_clients("")? {
            let s = summarize_unbilled(&self.unbilled_time(c.id, now)?);
            if s.pieces > 0 {
                v.push(UnbilledByClient { client_id: c.id, client: c.name, pieces: s.pieces, minutes: s.minutes, amount: s.amount });
            }
        }
        v.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.client.cmp(&b.client)));
        Ok(v)
    }

    /// Payments received this month (billing time zone), newest first.
    pub fn payments_this_month(&self, now: Ts) -> R<Vec<PaymentRow>> {
        let today = self.today(now)?;
        let mut st = self
            .conn
            .prepare(
                "SELECT p.id, c.name, a.invoice_id, COALESCE(i.number, ''), p.received_on, a.amount, p.method
                 FROM payments p JOIN payment_allocations a ON a.payment_id=p.id JOIN invoices i ON i.id=a.invoice_id JOIN clients c ON c.id=p.client_id
                 WHERE p.received_on >= ?1 AND p.received_on <= ?2 ORDER BY p.received_on DESC, p.id DESC",
            )
            .map_err(e)?;
        let v = st
            .query_map(params![date_text(month_start(today)), date_text(today)], |r| {
                Ok(PaymentRow {
                    id: r.get(0)?,
                    client: r.get(1)?,
                    invoice_id: r.get(2)?,
                    invoice_number: r.get(3)?,
                    received_on: r.get(4)?,
                    amount: r.get(5)?,
                    method: PaymentMethod::from_key(&r.get::<_, String>(6)?).unwrap_or(PaymentMethod::Other),
                })
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(v)
    }

    /// Contracts active today with fixed monthly fees, largest first.
    pub fn recurring(&self, now: Ts) -> R<Vec<RecurringRow>> {
        self.recurring_on(self.today(now)?)
    }

    /// The same on a given day (the revenue report's last day, #36).
    pub fn recurring_on(&self, today: NaiveDate) -> R<Vec<RecurringRow>> {
        let names: std::collections::HashMap<Id, String> = self.list_clients("")?.into_iter().map(|c| (c.id, c.name)).collect();
        // Contract products (#33) are monthly revenue too.
        let products = self.contract_product_monthly()?;
        let mut v: Vec<RecurringRow> = self
            .contracts(None)?
            .into_iter()
            .filter(|c| c.active_on(today) && c.monthly() + products.get(&c.id).copied().unwrap_or(0) > 0)
            .map(|c| RecurringRow { contract_id: c.id, client_id: c.client_id, client: names.get(&c.client_id).cloned().unwrap_or_default(), monthly: c.monthly() + products.get(&c.id).copied().unwrap_or(0), name: c.name })
            .collect();
        v.sort_by(|a, b| b.monthly.cmp(&a.monthly).then(a.client.cmp(&b.client)));
        Ok(v)
    }
}

/// The first day of the month of `d`.
fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}
