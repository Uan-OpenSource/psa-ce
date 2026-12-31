//! Ticket assignment history (#93). Every change of a ticket's assignee or team is kept with who
//! made it, when, and what it was before and after. The store records it with schema triggers
//! (so every path is covered); this module words it for the timeline, the report and the
//! watcher digest, so the three always say the same thing.

use crate::reports::{fig, report_period, table, ReportKind, ReportView};
use crate::{Id, Ts};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssignField {
    Assignee,
    Team,
}

impl AssignField {
    pub fn key(self) -> &'static str {
        match self {
            AssignField::Assignee => "assignee",
            AssignField::Team => "team",
        }
    }
    pub fn from_key(k: &str) -> Option<AssignField> {
        match k {
            "assignee" => Some(AssignField::Assignee),
            "team" => Some(AssignField::Team),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            AssignField::Assignee => "Assignee",
            AssignField::Team => "Team",
        }
    }
}

/// One row of a ticket's assignment history. Names are kept as they were when it happened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssignmentChange {
    pub id: Id,
    pub ticket_id: Id,
    pub field: AssignField,
    pub from_name: Option<String>,
    pub to_name: Option<String>,
    pub by_id: Option<Id>,
    pub at: Ts,
    /// The entry an upgrade wrote for what the ticket already had: not a change.
    pub starting: bool,
}

/// The one sentence for a change, without who or when.
pub fn assignment_text(field: AssignField, from: Option<&str>, to: Option<&str>, starting: bool) -> String {
    match (field, to, from) {
        (AssignField::Assignee, Some(t), _) if starting => format!("Started with {t} as assignee"),
        (AssignField::Team, Some(t), _) if starting => format!("Started in team {t}"),
        (AssignField::Assignee, Some(t), Some(f)) => format!("Assigned to {t} (was {f})"),
        (AssignField::Assignee, Some(t), None) => format!("Assigned to {t} (was unassigned)"),
        (AssignField::Assignee, None, Some(f)) => format!("Unassigned (was {f})"),
        (AssignField::Team, Some(t), Some(f)) => format!("Moved to team {t} (was {f})"),
        (AssignField::Team, Some(t), None) => format!("Moved to team {t} (was no team)"),
        (AssignField::Team, None, Some(f)) => format!("Taken out of team {f}"),
        (_, None, None) => "No change".into(),
    }
}

impl AssignmentChange {
    pub fn text(&self) -> String {
        assignment_text(self.field, self.from_name.as_deref(), self.to_name.as_deref(), self.starting)
    }
}

/// A row of the Assignment changes report.
#[derive(Debug, Clone, PartialEq)]
pub struct RepAssignment {
    pub id: Id,
    pub at: Ts,
    pub reference: String,
    pub client: String,
    pub field: AssignField,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Who made it, or "Automation or system".
    pub by: String,
}

pub fn assignments_view(rows: &[RepAssignment], from: NaiveDate, to: NaiveDate, when: &dyn Fn(Ts) -> String) -> ReportView {
    let assignee: Vec<&RepAssignment> = rows.iter().filter(|r| r.field == AssignField::Assignee).collect();
    let teams = rows.len() - assignee.len();
    let tickets: BTreeSet<&str> = rows.iter().map(|r| r.reference.as_str()).collect();
    let handed = assignee.iter().filter(|r| r.from.is_some() && r.to.is_some()).count();
    // Per person: received and handed on.
    let mut per: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for r in &assignee {
        if let Some(t) = &r.to {
            per.entry(t.clone()).or_default().0 += 1;
        }
        if let Some(f) = &r.from {
            per.entry(f.clone()).or_default().1 += 1;
        }
    }
    let (recv, gave): (i64, i64) = per.values().fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
    let per_rows = per.iter().map(|(n, (a, b))| vec![n.clone(), a.to_string(), b.to_string()]).collect();
    let list = rows
        .iter()
        .map(|r| vec![when(r.at), r.reference.clone(), r.client.clone(), r.field.label().to_string(), r.from.clone().unwrap_or_else(|| "None".into()), r.to.clone().unwrap_or_else(|| "None".into()), r.by.clone()])
        .collect();
    ReportView {
        kind: ReportKind::Assignments,
        title: "Assignment changes".into(),
        from: crate::date_text(from),
        to: crate::date_text(to),
        period: report_period(from, to),
        figures: vec![
            fig("changes", "Changes", rows.len().to_string()),
            fig("assignee_changes", "Assignee changes", assignee.len().to_string()),
            fig("team_changes", "Team changes", teams.to_string()),
            fig("handed_on", "Handed from one person to another", handed.to_string()),
            fig("tickets", "Tickets affected", tickets.len().to_string()),
        ],
        tables: vec![
            table("by_person", "By person (assignee changes)", &[("Person", false), ("Received", true), ("Handed on", true)], per_rows, Some(vec!["Total".into(), recv.to_string(), gave.to_string()])),
            table("changes", "Changes", &[("When", false), ("Ticket", false), ("Client", false), ("What", false), ("From", false), ("To", false), ("By", false)], list, None),
        ],
        notes: vec!["Every change of a ticket's assignee or team made in the range, from the ticket history; the starting entry written for tickets that existed before the history began is not a change and is left out.".into()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        crate::parse_date(s).unwrap()
    }

    #[test]
    fn each_change_has_one_plain_sentence() {
        use AssignField::*;
        assert_eq!(assignment_text(Assignee, Some("Casey"), Some("Avery"), false), "Assigned to Avery (was Casey)");
        assert_eq!(assignment_text(Assignee, None, Some("Avery"), false), "Assigned to Avery (was unassigned)");
        assert_eq!(assignment_text(Assignee, Some("Casey"), None, false), "Unassigned (was Casey)");
        assert_eq!(assignment_text(Team, None, Some("Support"), false), "Moved to team Support (was no team)");
        assert_eq!(assignment_text(Team, Some("Support"), Some("Projects"), false), "Moved to team Projects (was Support)");
        assert_eq!(assignment_text(Team, Some("Support"), None, false), "Taken out of team Support");
        assert_eq!(assignment_text(Assignee, None, Some("Avery"), true), "Started with Avery as assignee");
    }

    #[test]
    fn the_report_counts_equal_its_list() {
        let r = |id, field, from: Option<&str>, to: Option<&str>, reference: &str| RepAssignment { id, at: 100 + id, reference: reference.into(), client: "Acme".into(), field, from: from.map(Into::into), to: to.map(Into::into), by: "Robin".into() };
        let rows = vec![
            r(1, AssignField::Assignee, None, Some("Avery"), "T-1"),
            r(2, AssignField::Assignee, Some("Avery"), Some("Blair"), "T-1"),
            r(3, AssignField::Team, None, Some("Support"), "T-2"),
            r(4, AssignField::Assignee, Some("Blair"), None, "T-3"),
        ];
        let v = assignments_view(&rows, d("2026-12-01"), d("2026-12-14"), &|t| t.to_string());
        let f = |id: &str| v.figures.iter().find(|x| x.id == id).unwrap().value.clone();
        assert_eq!((f("changes"), f("assignee_changes"), f("team_changes"), f("handed_on"), f("tickets")), ("4".into(), "3".into(), "1".into(), "1".into(), "3".into()));
        let by = v.tables.iter().find(|t| t.id == "by_person").unwrap();
        assert_eq!(by.rows, vec![vec!["Avery", "1", "1"], vec!["Blair", "1", "1"]]);
        assert_eq!(by.total.as_ref().unwrap(), &vec!["Total", "2", "2"]);
        assert_eq!(v.tables.iter().find(|t| t.id == "changes").unwrap().rows.len(), 4);
    }
}
