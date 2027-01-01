//! The parts of `dispatch_view`'s answer the schedule reads.

use serde::Deserialize;

#[derive(Deserialize, Clone)]
pub struct Unscheduled {
    pub id: i64,
    pub reference: String,
    pub title: String,
    pub client: String,
    pub priority: String,
    pub assignee: String,
    pub assignee_id: Option<i64>,
    pub sla: String,
    pub late: bool,
}

#[derive(Deserialize, Clone)]
pub struct Block {
    pub day: i64,
    pub from_min: i64,
    pub to_min: i64,
}

#[derive(Deserialize, Clone)]
pub struct Stored {
    pub id: i64,
    pub tech_id: i64,
    pub ticket_id: Option<i64>,
    pub kind: String,
    pub title: String,
    pub travel_before_min: i64,
    pub travel_after_min: i64,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct Entry {
    pub entry: Stored,
    pub kind_label: String,
    pub ticket_ref: String,
    pub ticket_title: String,
    pub client: String,
    /// The day and times in words.
    pub when: String,
    /// "2026-12-29T09:00".
    pub start_input: String,
    pub end_input: String,
    pub blocks: Vec<Block>,
    pub conflicts: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct Person {
    pub id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct TechDay {
    pub open_min: Option<i64>,
    pub close_min: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Column {
    pub id: i64,
    pub calendar_id: Option<i64>,
    pub calendar: String,
    pub days: Vec<TechDay>,
}

/// A business-hours calendar somebody can work to; `value` is its id.
#[derive(Deserialize, Clone)]
pub struct Calendar {
    pub value: String,
    pub label: String,
}

#[derive(Deserialize, Clone, Default)]
pub struct Dispatch {
    pub dates: Vec<String>,
    pub day_labels: Vec<String>,
    pub techs: Vec<Column>,
    pub people: Vec<Person>,
    pub entries: Vec<Entry>,
    pub unscheduled: Vec<Unscheduled>,
    pub calendars: Vec<Calendar>,
    pub kinds: Vec<crate::ticket::Kind>,
    pub me: i64,
    pub today: String,
}
