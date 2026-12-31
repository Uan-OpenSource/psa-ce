//! Saved views of a list (#97): a person's own saved state of one list screen.

use crate::Id;
use serde::{Deserialize, Serialize};

/// One saved view. `config` is the screen's own JSON (`{ filters, sort, columns }`); the server only
/// checks that it is JSON and small.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    pub id: Id,
    pub screen: String,
    pub name: String,
    pub config: String,
    /// Shown as a button above the list (the owner's choice).
    pub pinned: bool,
    /// Everyone on the team can use it; only the owner changes it.
    pub shared: bool,
    /// Made by the person asking (only these can be changed).
    pub mine: bool,
    /// Who made it.
    pub owner: String,
}
