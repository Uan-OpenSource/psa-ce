//! Reports (#36): each report's lists, gathered in SQL from their source rows. The figures are
//! worked out from these lists in `psa_core::reports`, so a figure always equals its list.
//! Layout 37 gives the starting Manager and Finance roles the new "Reports: view".

use crate::charges::grant_new;
use crate::{e, Desk, R};

use psa_core::*;
use rusqlite::{params, Transaction};

pub(crate) fn layout37(tx: &Transaction) -> rusqlite::Result<()> {
    grant_new(tx, &[(2, Area::Reports, &[Verb::View]), (4, Area::Reports, &[Verb::View])])
}

/// What an invoice line bills (#36 by service, #27 account codes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LineItemRef {
    Service(Id),
    ChargeItem(Id),
    Other,
}

/// One line of a finalized invoice with what it bills.
#[derive(Debug, Clone, PartialEq)]
pub struct LineItem {
    pub invoice_id: Id,
    pub invoice: String,
    pub client: String,
    pub issued_on: String,
    pub line_id: Id,
    pub description: String,
    pub amount: Cents,
    pub tax: Cents,
    pub item: LineItemRef,
    /// The service, charge item or product name; "Other lines" for typed lines.
    pub item_name: String,
}

const TICKET_COLS: &str = "SELECT t.id, t.number, t.title, c.name, b.name, COALESCE(u.name, 'Unassigned'), t.priority_id, tp.name, ts.name, ts.kind, t.created_at
     FROM tickets t JOIN ticket_priorities tp ON tp.id = t.priority_id JOIN ticket_statuses ts ON ts.id = t.status_id JOIN clients c ON c.id = t.client_id JOIN boards b ON b.id = t.board_id LEFT JOIN techs u ON u.id = t.assignee_id";

impl Desk {
    /// The first moment of `from` and of the day after `to`, in the billing time zone.
    pub fn report_bounds(&self, from: NaiveDate, to: NaiveDate) -> R<(Ts, Ts)> {
        let z = self.billing_zone()?;
        Ok((day_start(&z, from), day_start(&z, to.succ_opt().unwrap_or(to))))
    }

    fn rep_tickets(&self, cond: &str, a: Ts, b: Ts) -> R<Vec<RepTicket>> {
        let sql = format!("{TICKET_COLS} WHERE {cond} ORDER BY t.created_at, t.number");
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map(params![a, b], |r| {
                Ok((r.get::<_, Id>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, Id>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?, r.get::<_, String>(9)?, r.get::<_, Ts>(10)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(id, number, title, client, board, tech, p, pname, s, kind, created_at)| RepTicket {
                id,
                reference: self.reference(number),
                title,
                client,
                board,
                tech,
                priority_id: p,
                priority: pname,
                status: s,
                kind: StatusKind::from_key(&kind).unwrap_or(StatusKind::Open),
                created_at,
            })
            .collect())
    }

    /// One ticket as the reports show it (#42).
    pub(crate) fn rep_ticket(&self, id: Id) -> R<Option<RepTicket>> {
        Ok(self.rep_tickets("t.id = ?1 AND ?2 = ?2", id, 0)?.into_iter().next())
    }

    /// Tickets made in the range, and tickets moved to Resolved or Closed in it.
    pub fn report_tickets(&self, from: NaiveDate, to: NaiveDate) -> R<TicketsData> {
        let (a, b) = self.report_bounds(from, to)?;
        Ok(TicketsData {
            opened: self.rep_tickets("t.created_at >= ?1 AND t.created_at < ?2", a, b)?,
            finished: self.rep_tickets("EXISTS (SELECT 1 FROM status_changes s WHERE s.ticket_id = t.id AND s.to_status IN ('resolved','closed') AND s.at >= ?1 AND s.at < ?2)", a, b)?,
        })
    }

    /// Each ticket made in the range with how its two clocks came out (as of `now`).
    pub fn report_sla(&self, from: NaiveDate, to: NaiveDate, now: Ts) -> R<Vec<RepSlaRow>> {
        let (a, b) = self.report_bounds(from, to)?;
        let mut out = vec![];
        for t in self.rep_tickets("t.created_at >= ?1 AND t.created_at < ?2", a, b)? {
            let full = self.ticket(t.id)?;
            let (_, _, c) = crate::ticket_clocks(&self.conn, &full, now).map_err(e)?;
            out.push(RepSlaRow { response: SlaOutcome::of(&c.response), resolution: SlaOutcome::of(&c.resolution), ticket: t });
        }
        Ok(out)
    }

    /// Time entries starting in the range (a running one counts to now), by tech then start.
    pub fn report_time(&self, from: NaiveDate, to: NaiveDate, now: Ts) -> R<Vec<RepTime>> {
        let (a, b) = self.report_bounds(from, to)?;
        let mut st = self
            .conn
            .prepare(
                "SELECT x.id, u.name, t.number, c.name, x.started_at, x.ended_at, x.billable, COALESCE(w.name, 'No type')
                 FROM time_entries x JOIN techs u ON u.id = x.tech_id JOIN tickets t ON t.id = x.ticket_id JOIN clients c ON c.id = t.client_id
                 LEFT JOIN work_types w ON w.id = x.work_type_id
                 WHERE x.started_at >= ?1 AND x.started_at < ?2 ORDER BY u.name COLLATE NOCASE, x.started_at, x.id",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![a, b], |r| {
                Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?, r.get::<_, Ts>(4)?, r.get::<_, Option<Ts>>(5)?, r.get::<_, bool>(6)?, r.get::<_, String>(7)?))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(id, tech, number, client, start, end, billable, work_type)| RepTime {
                id,
                tech,
                reference: self.reference(number),
                client,
                started_at: start,
                minutes: ((end.unwrap_or(now) - start + 59) / 60).max(0),
                billable,
                work_type,
            })
            .collect())
    }

    /// The lines of finalized invoices issued in the range (inclusive dates), with what each bills.
    pub fn line_items(&self, from: NaiveDate, to: NaiveDate) -> R<Vec<LineItem>> {
        let mut st = self
            .conn
            .prepare(
                "SELECT i.id, i.number, c.name, i.issued_on, l.id, l.description, l.amount, l.tax,
                   (SELECT s.id FROM contract_lines cl JOIN services s ON s.id = cl.service_id WHERE cl.id = l.contract_line_id),
                   (SELECT s.name FROM contract_lines cl JOIN services s ON s.id = cl.service_id WHERE cl.id = l.contract_line_id),
                   COALESCE((SELECT ch.item_id FROM invoice_charges ic JOIN charges ch ON ch.id = ic.charge_id WHERE ic.invoice_line_id = l.id ORDER BY ic.charge_id LIMIT 1),
                            (SELECT lc.item_id FROM invoice_line_costs lc WHERE lc.invoice_line_id = l.id),
                            (SELECT cp.item_id FROM invoice_product_months pm JOIN contract_products cp ON cp.id = pm.contract_product_id WHERE pm.invoice_line_id = l.id LIMIT 1))
                 FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id JOIN clients c ON c.id = i.client_id
                 WHERE i.state = 'finalized' AND i.issued_on >= ?1 AND i.issued_on <= ?2 ORDER BY i.issued_on, i.number, l.id",
            )
            .map_err(e)?;
        let rows = st
            .query_map(params![date_text(from), date_text(to)], |r| {
                Ok((
                    (r.get::<_, Id>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?),
                    (r.get::<_, Id>(4)?, r.get::<_, String>(5)?, r.get::<_, Cents>(6)?, r.get::<_, Cents>(7)?),
                    (r.get::<_, Option<Id>>(8)?, r.get::<_, Option<String>>(9)?, r.get::<_, Option<Id>>(10)?),
                ))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let items: std::collections::HashMap<Id, String> = self.charge_items()?.into_iter().map(|c| (c.id, c.name)).collect();
        Ok(rows
            .into_iter()
            .map(|((invoice_id, invoice, client, issued_on), (line_id, description, amount, tax), (svc, svc_name, item))| {
                let (item, item_name) = match (svc, item) {
                    (Some(s), _) => (LineItemRef::Service(s), svc_name.unwrap_or_default()),
                    (None, Some(i)) => (LineItemRef::ChargeItem(i), items.get(&i).cloned().unwrap_or_default()),
                    _ => (LineItemRef::Other, "Other lines".to_string()),
                };
                LineItem { invoice_id, invoice, client, issued_on, line_id, description, amount, tax, item, item_name }
            })
            .collect())
    }

    /// Invoices, credit notes and payments in the range, the lines by what they bill, and the
    /// contracts' monthly revenue on the range's last day.
    pub fn report_revenue(&self, from: NaiveDate, to: NaiveDate) -> R<RevenueData> {
        let (f, t) = (date_text(from), date_text(to));
        let mut st = self
            .conn
            .prepare(
                "SELECT i.id, i.number, c.name, i.issued_on, COALESCE(SUM(l.amount), 0), COALESCE(SUM(l.tax), 0)
                 FROM invoices i JOIN clients c ON c.id = i.client_id LEFT JOIN invoice_lines l ON l.invoice_id = i.id
                 WHERE i.state = 'finalized' AND i.issued_on >= ?1 AND i.issued_on <= ?2 GROUP BY i.id ORDER BY i.issued_on, i.number",
            )
            .map_err(e)?;
        let invoices = st
            .query_map(params![f, t], |r| Ok(RepInvoice { id: r.get(0)?, number: r.get(1)?, client: r.get(2)?, issued_on: r.get(3)?, amount: r.get(4)?, tax: r.get(5)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut st = self
            .conn
            .prepare(
                "SELECT n.number, c.name, COALESCE(i.number, ''), n.issued_on, n.amount FROM credit_notes n JOIN clients c ON c.id = n.client_id JOIN invoices i ON i.id = n.invoice_id
                 WHERE n.issued_on >= ?1 AND n.issued_on <= ?2 ORDER BY n.issued_on, n.number",
            )
            .map_err(e)?;
        let credits = st
            .query_map(params![f, t], |r| Ok(RepCredit { number: r.get(0)?, client: r.get(1)?, invoice: r.get(2)?, issued_on: r.get(3)?, amount: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let mut st = self
            .conn
            .prepare("SELECT p.id, c.name, p.received_on, p.amount, p.reference FROM payments p JOIN clients c ON c.id = p.client_id WHERE p.received_on >= ?1 AND p.received_on <= ?2 ORDER BY p.received_on, p.id")
            .map_err(e)?;
        let payments = st
            .query_map(params![f, t], |r| Ok(RepPayment { id: r.get(0)?, client: r.get(1)?, received_on: r.get(2)?, amount: r.get(3)?, reference: r.get(4)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        let lines = self.line_items(from, to)?.into_iter().map(|l| RepLine { invoice: l.invoice, client: l.client, item: l.item_name, amount: l.amount }).collect();
        let recurring = self.recurring_on(to)?.into_iter().map(|r| RepRecurring { client: r.client, contract: r.name, monthly: r.monthly }).collect();
        Ok(RevenueData { invoices, credits, payments, lines, recurring })
    }
}
