//! Money at a glance (#58). The figures are counted here in SQL, the lists they open are filtered
//! with the core's rules (`psa_core::glance`), and `tests_glance.rs` checks the two agree.

use crate::credits::owed_sql;
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::params;
use std::collections::HashMap;

impl Desk {
    /// The newest payment date of each invoice that has one.
    fn last_paid(&self) -> R<HashMap<Id, NaiveDate>> {
        let mut st = self.conn.prepare("SELECT a.invoice_id, MAX(p.received_on) FROM payment_allocations a JOIN payments p ON p.id = a.payment_id GROUP BY a.invoice_id").map_err(e)?;
        let v = st.query_map([], |r| Ok((r.get::<_, Id>(0)?, r.get::<_, String>(1)?))).map_err(e)?.collect::<Result<Vec<_>, _>>().map_err(e)?;
        Ok(v.into_iter().filter_map(|(i, d)| parse_date(&d).ok().map(|d| (i, d))).collect())
    }

    /// The invoices a figure opens (one client or all), in the invoice list's order.
    pub fn invoice_set(&self, client_id: Option<Id>, set: InvoiceSet, now: Ts) -> R<Vec<InvoiceSummary>> {
        let today = self.today(now)?;
        let paid = self.last_paid()?;
        Ok(self.invoices(client_id, None)?.into_iter().filter(|i| set.holds(i, paid.get(&i.id).copied(), today)).collect())
    }

    /// The invoice list's four figures, counted in SQL.
    pub fn invoice_glance(&self, client_id: Option<Id>, now: Ts) -> R<InvoiceGlance> {
        let today = self.today(now)?;
        let owed = owed_sql("i.id");
        let total = "(SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines WHERE invoice_id = i.id)";
        let q = |what: &str, cond: &str| -> R<CountAmount> {
            self.conn
                .query_row(
                    &format!("SELECT COUNT(*), COALESCE(SUM({what}), 0) FROM invoices i WHERE (?1 IS NULL OR i.client_id = ?1) AND {cond}"),
                    params![client_id, date_text(today), date_text(paid_window_start(today))],
                    |r| Ok(CountAmount { count: r.get(0)?, amount: r.get(1)? }),
                )
                .map_err(e)
        };
        let last_paid = "(SELECT MAX(p.received_on) FROM payment_allocations a JOIN payments p ON p.id = a.payment_id WHERE a.invoice_id = i.id)";
        Ok(InvoiceGlance {
            draft: q(total, "i.state = 'draft' AND ?2 IS NOT NULL AND ?3 IS NOT NULL")?,
            open: q(&owed, &format!("i.state = 'finalized' AND {owed} > 0 AND ?2 IS NOT NULL AND ?3 IS NOT NULL"))?,
            overdue: q(&owed, &format!("i.state = 'finalized' AND {owed} > 0 AND i.due_on < ?2 AND ?3 IS NOT NULL"))?,
            paid_30: q(total, &format!("i.state = 'finalized' AND {owed} <= 0 AND {last_paid} >= ?3 AND {last_paid} <= ?2"))?,
        })
    }

    /// The client page's money header.
    pub fn client_glance(&self, client_id: Id, now: Ts) -> R<ClientGlance> {
        self.client(client_id)?;
        let invoiced: (i64, Cents) = self
            .conn
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM((SELECT COALESCE(SUM(amount + tax), 0) FROM invoice_lines WHERE invoice_id = i.id)), 0) FROM invoices i WHERE i.client_id = ?1 AND i.state = 'finalized'",
                [client_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(e)?;
        let has_prepaid: i64 = self.conn.query_row("SELECT COUNT(*) FROM prepaid_ledger WHERE client_id = ?1", [client_id], |r| r.get(0)).map_err(e)?;
        Ok(ClientGlance {
            balance: self.invoice_glance(Some(client_id), now)?.open.amount,
            prepaid_minutes: if has_prepaid > 0 { Some(self.prepaid_left(client_id)?) } else { None },
            credit: self.credit_available(client_id, now)?,
            invoiced: invoiced.1,
            invoices: invoiced.0,
        })
    }
}
