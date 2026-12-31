//! The parts of the server's answers these screens read. The server's own view types are private,
//! so each screen names the fields it needs.

use serde::Deserialize;

#[derive(Deserialize, Clone, Default)]
pub struct Me {
    pub user: SignedIn,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub role_names: Vec<String>,
    #[serde(default)]
    pub email: String,
    /// "system" or a theme's name; none until they chose.
    #[serde(default)]
    pub theme: Option<String>,
}

impl Me {
    /// Only hides what the role cannot use; the server is what refuses.
    pub fn can(&self, key: &str) -> bool {
        self.permissions.iter().any(|p| p == key)
    }
}

#[derive(Deserialize, Clone)]
pub struct Person {
    pub id: i64,
    pub name: String,
    pub username: String,
}

#[derive(Deserialize)]
pub struct Auth {
    pub needs_setup: bool,
    pub setup_people: Vec<Person>,
    /// Why the data file could not be opened, if it could not.
    #[serde(default)]
    pub startup_note: Option<String>,
}

#[derive(Deserialize, Clone, Default)]
pub struct SignedIn {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub username: String,
}

#[derive(Deserialize, Clone)]
pub struct Chip {
    pub id: i64,
    pub name: String,
    pub colour: String,
}

#[derive(Deserialize, Clone)]
pub struct Row {
    pub id: i64,
    pub reference: String,
    pub title: String,
    pub client_name: String,
    pub status: Chip,
    pub priority: Chip,
    pub assignee_name: Option<String>,
    pub sla: String,
    pub overdue: bool,
}

#[derive(Deserialize, Clone)]
pub struct ClientRow {
    pub id: i64,
    pub name: String,
    pub phone: String,
    pub open_tickets: i64,
}

#[derive(Deserialize, Clone, Default)]
pub struct Page {
    pub rows: Vec<Row>,
    pub total: i64,
}
