//! Global search (#98): what one search box finds, and which kinds a person may be shown.

use crate::Id;
use serde::{Deserialize, Serialize};

/// Which kinds of record a search may look in. The server sets it from the person's role, so a
/// kind they cannot open is never searched, never returned.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SearchScope {
    pub tickets: bool,
    /// Clients and their contacts.
    pub clients: bool,
    pub invoices: bool,
    pub quotes: bool,
    pub assets: bool,
}

/// One result: `kind` is "ticket", "client", "contact", "invoice", "quote" or "asset".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub kind: String,
    pub id: Id,
    /// The main line: a ticket's reference and subject, a name, a number.
    pub title: String,
    /// The second line: the client, the email, the serial.
    pub detail: String,
    /// The client it belongs to (to open the client for a contact), when there is one.
    pub client_id: Option<Id>,
}
