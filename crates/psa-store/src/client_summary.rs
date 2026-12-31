//! Client summary storage (#22): locations, notes, and the summary put together from the
//! tickets, invoices, unbilled time, contracts and contacts.

use super::{e, Desk, R};
use psa_core::*;
use rusqlite::{params, OptionalExtension, Transaction};

/// Layout 16 (#22): client locations.
pub(crate) fn layout16(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch(
        r#"
CREATE TABLE client_locations (
  id INTEGER PRIMARY KEY,
  client_id INTEGER NOT NULL REFERENCES clients(id),
  name TEXT NOT NULL,
  address TEXT NOT NULL DEFAULT ''
);
CREATE INDEX client_locations_client ON client_locations(client_id);
"#,
    )
}

impl Desk {
    pub fn locations(&self, client_id: Id) -> R<Vec<Location>> {
        let mut st = self.conn.prepare("SELECT id, client_id, name, address FROM client_locations WHERE client_id=?1 ORDER BY name COLLATE NOCASE, id").map_err(e)?;
        let rows = st
            .query_map([client_id], |r| Ok(Location { id: r.get(0)?, client_id: r.get(1)?, name: r.get(2)?, address: r.get(3)? }))
            .map_err(e)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(e)?;
        Ok(rows)
    }

    pub fn add_location(&self, l: &Location) -> R<Id> {
        self.client(l.client_id)?;
        validate_location(l)?;
        self.conn
            .execute("INSERT INTO client_locations(client_id, name, address) VALUES (?1,?2,?3)", params![l.client_id, l.name.trim(), l.address.trim()])
            .map_err(e)?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Name and address; a location stays with its client.
    pub fn update_location(&self, l: &Location) -> R<()> {
        let owner: Option<Id> = self.conn.query_row("SELECT client_id FROM client_locations WHERE id=?1", [l.id], |r| r.get(0)).optional().map_err(e)?;
        if owner != Some(l.client_id) {
            return Err("That location is not this client's.".into());
        }
        validate_location(l)?;
        self.conn.execute("UPDATE client_locations SET name=?2, address=?3 WHERE id=?1", params![l.id, l.name.trim(), l.address.trim()]).map_err(e)?;
        Ok(())
    }

    pub fn set_client_notes(&self, client_id: Id, notes: &str) -> R<()> {
        self.client(client_id)?;
        validate_client_notes(notes)?;
        self.conn.execute("UPDATE clients SET notes=?2 WHERE id=?1", params![client_id, notes.trim()]).map_err(e)?;
        Ok(())
    }

    /// One client at a glance: open tickets (late and oldest), money owed by age, unbilled
    /// work, contracts active today, contacts, locations and notes.
    pub fn client_summary(&self, client_id: Id, now: Ts) -> R<ClientSummary> {
        let client = self.client(client_id)?;
        let filter = TicketFilter { client_id: Some(client_id), ..Default::default() };
        let open = self.list_tickets(&filter, Sort { column: SortColumn::Age, descending: true }, 0, 100_000, now)?.rows;
        let today = self.today(now)?;
        Ok(ClientSummary {
            tickets: summarize_tickets(&open),
            owed: self.client_ageing(client_id, now)?,
            unbilled: summarize_unbilled(&self.unbilled_time(client_id, now)?),
            contracts: self.contracts(Some(client_id))?.into_iter().filter(|c| c.active_on(today)).collect(),
            contacts: self.contacts(client_id)?,
            locations: self.locations(client_id)?,
            client,
        })
    }
}
