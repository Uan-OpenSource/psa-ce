//! Pending ticket charges on the invoice draft (#51). A billable charge not on an invoice is
//! pending; it goes onto a draft as one line, kept to that line by `invoice_charges` (keyed by the
//! charge, so never on two invoices). Taking the line off the draft puts the charge back.

use crate::charges::{charge_from_row, CHARGE_COLS, CHARGE_FROM};
use crate::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, Transaction};

/// A pending charge with what the draft's panel shows about its ticket.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingCharge {
    pub charge: Charge,
    /// Reference ("T-000123"), title and status row of the ticket, when it is on one.
    pub ticket: Option<(String, String, Id)>,
}

impl PendingCharge {
    /// What the invoice line is called: the ticket's reference and title.
    pub fn label(&self) -> String {
        self.ticket.as_ref().map(|(r, t, _)| format!("{r} {t}")).unwrap_or_default()
    }
}

impl Desk {
    /// The client's billable charges not on any invoice, oldest first. `statuses` (empty: all)
    /// keeps charges whose ticket has one of them; `up_to` ("2026-12-31") keeps work done by then.
    pub fn pending_charges(&self, client_id: Id, statuses: &[Id], up_to: Option<&str>) -> R<Vec<PendingCharge>> {
        let sql = format!(
            "SELECT {CHARGE_COLS}, t.number, t.title, t.status_id {CHARGE_FROM} LEFT JOIN tickets t ON t.id = c.ticket_id
             WHERE c.client_id=?1 AND c.removed=0 AND c.billing='billable' AND ic.charge_id IS NULL AND (?2 IS NULL OR c.on_date <= ?2)
             ORDER BY c.on_date, c.id"
        );
        let mut st = self.conn.prepare(&sql).map_err(e)?;
        let rows = st
            .query_map(params![client_id, up_to], |r| {
                let c = charge_from_row(r)?;
                let n: Option<i64> = r.get(19)?;
                let title: Option<String> = r.get(20)?;
                let status: Option<Id> = r.get(21)?;
                Ok((c, n, title, status))
            })
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows
            .into_iter()
            .map(|(charge, n, title, status)| PendingCharge {
                charge,
                ticket: n.map(|n| (self.reference(n), title.unwrap_or_default(), status.unwrap_or(Status::Open.builtin_id()))),
            })
            .filter(|p| statuses.is_empty() || p.ticket.is_none() || p.ticket.as_ref().is_some_and(|t| statuses.contains(&t.2)))
            .collect())
    }

    /// Puts pending charges on a draft, one line each. All or nothing: a charge that is not the
    /// invoice's client's, not billable, removed or already on an invoice refuses the lot.
    pub fn add_charges_to_invoice(&mut self, invoice_id: Id, charge_ids: &[Id]) -> R<usize> {
        let inv = self.draft(invoice_id)?;
        if charge_ids.is_empty() {
            return Err("Choose the charges to add.".into());
        }
        let pending = self.pending_charges(inv.client_id, &[], None)?;
        let mut picked = Vec::new();
        for id in charge_ids {
            match pending.iter().find(|p| p.charge.id == *id) {
                Some(p) => picked.push(p.clone()),
                None => return Err("That charge is not pending for this client; it may be on another invoice already.".into()),
            }
        }
        let rate = if inv.tax_region.is_empty() { None } else { Some(inv.tax_rate_ppm) };
        let tx = self.conn.transaction().map_err(e)?;
        let n = put_charges_in(&tx, invoice_id, rate, &picked)?;
        tx.commit().map_err(e)?;
        Ok(n)
    }
}

/// One charge as a pending charge with no ticket (a product put straight on a draft, #33).
pub(crate) fn pending_charge_in(tx: &Transaction, charge_id: Id) -> R<PendingCharge> {
    let charge = tx.query_row(&format!("SELECT {CHARGE_COLS} {CHARGE_FROM} WHERE c.id=?1"), [charge_id], charge_from_row).map_err(e)?;
    Ok(PendingCharge { charge, ticket: None })
}

/// Writes one line per charge and ties the charge to it.
pub(crate) fn put_charges_in(tx: &Transaction, invoice_id: Id, rate: Option<i64>, charges: &[PendingCharge]) -> R<usize> {
    for p in charges {
        let l = charge_line(&p.charge, &p.label(), rate)?;
        let line_id = crate::invoice::insert_line(tx, invoice_id, &l)?;
        tx.execute("INSERT INTO invoice_charges(charge_id, invoice_line_id) VALUES (?1,?2)", params![p.charge.id, line_id]).map_err(e)?;
    }
    Ok(charges.len())
}
