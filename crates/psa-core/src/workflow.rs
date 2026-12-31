//! Custom statuses per board and custom priorities (#77).
//!
//! A status is a row (name, colour, kind, whether it pauses the SLA clock, order, global or one
//! board) and a ticket points at it by id. The fixed `Status` enum survives only as each row's
//! hidden *base*: the six built-in rows are the six old values with fixed ids 1-6, and a custom
//! row takes the base of its kind, so every rule that needs open / waiting / resolved / closed
//! meaning (active tickets, first response, surveys, the allowed moves) keeps reading the base.
//! A priority is a row (name, colour, order) with fixed ids 1-4 for the four old values; the
//! order alone ranks tickets in the queue and decides "priority at least".

use crate::{Id, Priority, Status};
use serde::{Deserialize, Serialize};

/// The colour names the screens know. A row stores the name, never a code.
pub const COLOURS: [&str; 8] = ["grey", "blue", "green", "amber", "red", "purple", "teal", "pink"];
pub const WORKFLOW_NAME_MAX: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    Open,
    Waiting,
    Resolved,
    Closed,
}

impl StatusKind {
    pub const ALL: [StatusKind; 4] = [StatusKind::Open, StatusKind::Waiting, StatusKind::Resolved, StatusKind::Closed];

    pub fn key(self) -> &'static str {
        match self {
            StatusKind::Open => "open",
            StatusKind::Waiting => "waiting",
            StatusKind::Resolved => "resolved",
            StatusKind::Closed => "closed",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            StatusKind::Open => "Open",
            StatusKind::Waiting => "Waiting",
            StatusKind::Resolved => "Resolved",
            StatusKind::Closed => "Closed",
        }
    }
    pub fn from_key(s: &str) -> Option<StatusKind> {
        StatusKind::ALL.into_iter().find(|k| k.key() == s)
    }
    /// The old fixed status a custom row of this kind is read as.
    pub fn base(self) -> Status {
        match self {
            StatusKind::Open => Status::Open,
            StatusKind::Waiting => Status::WaitingOnClient,
            StatusKind::Resolved => Status::Resolved,
            StatusKind::Closed => Status::Closed,
        }
    }
    pub fn of(s: Status) -> StatusKind {
        match s {
            Status::New | Status::Open => StatusKind::Open,
            Status::WaitingOnClient | Status::WaitingOnVendor => StatusKind::Waiting,
            Status::Resolved => StatusKind::Resolved,
            Status::Closed => StatusKind::Closed,
        }
    }
    /// Still needs work (counts toward the queue).
    pub fn is_active(self) -> bool {
        matches!(self, StatusKind::Open | StatusKind::Waiting)
    }
    /// Only open and waiting statuses can be set to pause the clock.
    pub fn can_pause(self) -> bool {
        self.is_active()
    }
}

impl Status {
    /// The fixed id of the built-in status row: New 1 to Closed 6.
    pub fn builtin_id(self) -> Id {
        match self {
            Status::New => 1,
            Status::Open => 2,
            Status::WaitingOnClient => 3,
            Status::WaitingOnVendor => 4,
            Status::Resolved => 5,
            Status::Closed => 6,
        }
    }
    pub fn from_builtin_id(id: Id) -> Option<Status> {
        Status::ALL.into_iter().find(|s| s.builtin_id() == id)
    }
}

impl Priority {
    /// The fixed id of the built-in priority row: Low 1, Normal 2, High 3, Urgent 4.
    pub fn builtin_id(self) -> Id {
        match self {
            Priority::Low => 1,
            Priority::Normal => 2,
            Priority::High => 3,
            Priority::Urgent => 4,
        }
    }
    pub fn from_builtin_id(id: Id) -> Option<Priority> {
        Priority::ALL.into_iter().find(|p| p.builtin_id() == id)
    }
}

/// One status row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusDef {
    pub id: Id,
    pub name: String,
    pub colour: String,
    pub kind: StatusKind,
    /// The old fixed status the rules read (see the module note).
    pub base: Status,
    /// The SLA clock stops while a ticket is here (open and waiting kinds only).
    pub pauses_sla: bool,
    /// Lower first, in pick lists and in the Status sort.
    pub position: i64,
    /// None: every board. Some: that board only.
    pub board_id: Option<Id>,
    pub retired: bool,
    pub builtin: bool,
}

/// What a form sends to add or change a status row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusInput {
    pub name: String,
    pub colour: String,
    pub kind: StatusKind,
    pub pauses_sla: bool,
    pub board_id: Option<Id>,
}

/// One priority row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriorityDef {
    pub id: Id,
    pub name: String,
    pub colour: String,
    /// 1 is the most urgent; the queue works down from there.
    pub position: i64,
    pub retired: bool,
    pub builtin: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriorityInput {
    pub name: String,
    pub colour: String,
}

/// Every row, for the screens' pick lists and settings (retired ones included, flagged).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkflowChoices {
    pub statuses: Vec<StatusDef>,
    pub priorities: Vec<PriorityDef>,
}

/// The ticket's own status and priority as the screens draw them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chip {
    pub id: Id,
    pub name: String,
    pub colour: String,
}

/// The four built-in priority rows, most urgent first (what a new file holds).
pub fn builtin_priority_defs() -> Vec<PriorityDef> {
    let colour = |p: Priority| match p {
        Priority::Urgent => "red",
        Priority::High => "amber",
        Priority::Normal => "blue",
        Priority::Low => "grey",
    };
    Priority::ALL
        .iter()
        .enumerate()
        .map(|(i, p)| PriorityDef { id: p.builtin_id(), name: p.label().into(), colour: colour(*p).into(), position: i as i64 + 1, retired: false, builtin: true })
        .collect()
}

/// The six built-in status rows in lifecycle order (what a new file holds).
pub fn builtin_status_defs() -> Vec<StatusDef> {
    let colour = |s: Status| match s {
        Status::New => "purple",
        Status::Open => "blue",
        Status::WaitingOnClient => "amber",
        Status::WaitingOnVendor => "teal",
        Status::Resolved => "green",
        Status::Closed => "grey",
    };
    Status::ALL
        .iter()
        .map(|s| StatusDef {
            id: s.builtin_id(),
            name: s.label().into(),
            colour: colour(*s).into(),
            kind: StatusKind::of(*s),
            base: *s,
            pauses_sla: matches!(s, Status::WaitingOnClient | Status::WaitingOnVendor),
            position: s.builtin_id(),
            board_id: None,
            retired: false,
            builtin: true,
        })
        .collect()
}

impl Chip {
    /// The chip of a built-in status row (tests and a file that has not been customised).
    pub fn of_status(s: Status) -> Chip {
        let d = builtin_status_defs().into_iter().find(|d| d.base == s).unwrap();
        Chip { id: d.id, name: d.name, colour: d.colour }
    }
    pub fn of_priority(p: Priority) -> Chip {
        let d = builtin_priority_defs().into_iter().find(|d| d.id == p.builtin_id()).unwrap();
        Chip { id: d.id, name: d.name, colour: d.colour }
    }
}

pub fn colour_known(c: &str) -> bool {
    COLOURS.contains(&c)
}

fn validate_name(what: &str, name: &str) -> Result<String, String> {
    let n = name.trim();
    if n.is_empty() {
        return Err(format!("Give the {what} a name."));
    }
    if n.chars().count() > WORKFLOW_NAME_MAX {
        return Err(format!("Keep the {what} name under {} characters.", WORKFLOW_NAME_MAX + 1));
    }
    Ok(n.to_string())
}

fn validate_colour(c: &str) -> Result<(), String> {
    if colour_known(c) {
        Ok(())
    } else {
        Err(format!("Choose one of the colours: {}.", COLOURS.join(", ")))
    }
}

/// Two statuses can appear on the same board when either is global or both are the same board's.
pub fn statuses_overlap(a: Option<Id>, b: Option<Id>) -> bool {
    a.is_none() || b.is_none() || a == b
}

/// Checks a status form against the rows already there. `own` is the row being edited.
pub fn validate_status(input: &StatusInput, all: &[StatusDef], own: Option<&StatusDef>) -> Result<String, String> {
    let name = validate_name("status", &input.name)?;
    validate_colour(&input.colour)?;
    if input.pauses_sla && !input.kind.can_pause() {
        return Err("Only open and waiting statuses can pause the SLA clock: resolved and closed always stop it.".into());
    }
    if let Some(o) = own {
        if o.builtin && o.kind != input.kind {
            return Err(format!("{} is built in: its kind cannot change.", o.name));
        }
        if o.builtin && o.board_id != input.board_id {
            return Err(format!("{} is built in and belongs to every board.", o.name));
        }
        if o.base == Status::New && input.pauses_sla {
            return Err("New always runs the clock: the response clock starts there.".into());
        }
    }
    let lower = name.to_lowercase();
    if let Some(c) = all.iter().find(|s| Some(s.id) != own.map(|o| o.id) && !s.retired && s.name.to_lowercase() == lower && statuses_overlap(s.board_id, input.board_id)) {
        return Err(format!("There is already a status called {}.", c.name));
    }
    Ok(name)
}

pub fn validate_priority(input: &PriorityInput, all: &[PriorityDef], own: Option<Id>) -> Result<String, String> {
    let name = validate_name("priority", &input.name)?;
    validate_colour(&input.colour)?;
    let lower = name.to_lowercase();
    if let Some(c) = all.iter().find(|p| Some(p.id) != own && !p.retired && p.name.to_lowercase() == lower) {
        return Err(format!("There is already a priority called {}.", c.name));
    }
    Ok(name)
}

/// Whether a status can be picked for a ticket on `board_id`.
pub fn status_on_board(s: &StatusDef, board_id: Id) -> bool {
    s.board_id.is_none() || s.board_id == Some(board_id)
}

/// The statuses a ticket on `board_id` can be moved to: active rows of that board, in order.
pub fn statuses_for_board(all: &[StatusDef], board_id: Id) -> Vec<StatusDef> {
    let mut v: Vec<StatusDef> = all.iter().filter(|s| !s.retired && status_on_board(s, board_id)).cloned().collect();
    v.sort_by_key(|s| (s.position, s.id));
    v
}

/// A move between statuses. The lifecycle rules read the bases, so Closed can only reopen, and
/// two statuses with the same base (two kinds of "open") can always swap.
pub fn validate_status_move(from: &StatusDef, to: &StatusDef) -> Result<(), String> {
    if from.id == to.id {
        return Err(format!("The ticket is already {}.", to.name.to_lowercase()));
    }
    if from.base == to.base || from.base.can_move_to(to.base) {
        return Ok(());
    }
    Err(format!("A {} ticket cannot go straight to {}.", from.name.to_lowercase(), to.name.to_lowercase()))
}

/// The first active row of a kind a ticket on `board_id` can take (the board's own rows count
/// like global ones, by order). Used for Resolve and close and for a board change.
pub fn first_of_kind(all: &[StatusDef], board_id: Id, kind: StatusKind) -> Option<StatusDef> {
    statuses_for_board(all, board_id).into_iter().find(|s| s.kind == kind)
}

/// The steps "Resolve and close" takes from `from`: Resolved then Closed, or only Closed when
/// already resolved. Returns the rows to go through.
pub fn resolve_close_rows(all: &[StatusDef], board_id: Id, from: &StatusDef) -> Result<Vec<StatusDef>, String> {
    match from.kind {
        StatusKind::Closed => Err("The ticket is already closed.".into()),
        StatusKind::Resolved => {
            let c = first_of_kind(all, board_id, StatusKind::Closed).ok_or("This board has no active closed status.")?;
            Ok(vec![c])
        }
        _ => {
            let r = first_of_kind(all, board_id, StatusKind::Resolved).ok_or("This board has no active resolved status.")?;
            let c = first_of_kind(all, board_id, StatusKind::Closed).ok_or("This board has no active closed status.")?;
            Ok(vec![r, c])
        }
    }
}

/// Retiring a status: what must hold before it is allowed.
/// `open_tickets` is how many open or waiting tickets have it now; `replacement` is the row they would move to.
pub fn validate_status_retire(s: &StatusDef, all: &[StatusDef], open_tickets: i64, replacement: Option<&StatusDef>) -> Result<(), String> {
    if s.retired {
        return Ok(());
    }
    // Every kind keeps one active global row so every board can resolve and close.
    if s.board_id.is_none() && !all.iter().any(|o| o.id != s.id && !o.retired && o.board_id.is_none() && o.kind == s.kind) {
        return Err(format!("{} is the last active {} status for every board: add another one first.", s.name, s.kind.label().to_lowercase()));
    }
    if s.kind.is_active() && open_tickets > 0 {
        let r = replacement.ok_or_else(|| format!("{open_tickets} open ticket(s) have the status {}: choose a replacement for them first.", s.name))?;
        if r.id == s.id || r.retired || !r.kind.is_active() {
            return Err("The replacement must be another active open or waiting status.".into());
        }
        if !(r.board_id.is_none() || r.board_id == s.board_id) {
            return Err(format!("{} belongs to one board: choose a status for every board or the same board.", r.name));
        }
    }
    Ok(())
}

pub fn validate_priority_retire(p: &PriorityDef, all: &[PriorityDef], in_use: i64, replacement: Option<&PriorityDef>) -> Result<(), String> {
    if p.retired {
        return Ok(());
    }
    if !all.iter().any(|o| o.id != p.id && !o.retired) {
        return Err("There must be at least one active priority.".into());
    }
    if in_use > 0 {
        let r = replacement.ok_or_else(|| format!("{} is in use ({in_use} open ticket(s), board defaults or templates): choose a replacement first.", p.name))?;
        if r.id == p.id || r.retired {
            return Err("The replacement must be another active priority.".into());
        }
    }
    Ok(())
}

/// Ranks a priority for sorting: higher sorts first in the queue. Position 1 is the most urgent.
pub fn priority_rank(position: i64) -> i64 {
    -position
}

/// SLA target lookup with the fallback rule: the nearest more urgent priority that has a target,
/// else the nearest less urgent one. `has` tells whether a priority id has a target.
pub fn target_fallback(order: &[PriorityDef], id: Id, has: impl Fn(Id) -> bool) -> Option<Id> {
    if has(id) {
        return Some(id);
    }
    let mut sorted: Vec<&PriorityDef> = order.iter().collect();
    sorted.sort_by_key(|p| (p.position, p.id));
    let at = sorted.iter().position(|p| p.id == id)?;
    sorted[..at].iter().rev().chain(sorted[at + 1..].iter()).map(|p| p.id).find(|i| has(*i))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(id: Id, name: &str, kind: StatusKind, board: Option<Id>) -> StatusDef {
        StatusDef { id, name: name.into(), colour: "blue".into(), kind, base: kind.base(), pauses_sla: false, position: id, board_id: board, retired: false, builtin: false }
    }
    fn builtin_rows() -> Vec<StatusDef> {
        Status::ALL
            .iter()
            .map(|s| StatusDef {
                id: s.builtin_id(),
                name: s.label().into(),
                colour: "grey".into(),
                kind: StatusKind::of(*s),
                base: *s,
                pauses_sla: matches!(s, Status::WaitingOnClient | Status::WaitingOnVendor),
                position: s.builtin_id(),
                board_id: None,
                retired: false,
                builtin: true,
            })
            .collect()
    }
    fn input(name: &str, kind: StatusKind) -> StatusInput {
        StatusInput { name: name.into(), colour: "green".into(), kind, pauses_sla: false, board_id: None }
    }

    #[test]
    fn built_in_ids_are_fixed_and_round_trip() {
        for s in Status::ALL {
            assert_eq!(Status::from_builtin_id(s.builtin_id()), Some(s));
        }
        for p in Priority::ALL {
            assert_eq!(Priority::from_builtin_id(p.builtin_id()), Some(p));
        }
        assert_eq!((Status::New.builtin_id(), Status::Closed.builtin_id()), (1, 6));
        assert_eq!((Priority::Low.builtin_id(), Priority::Urgent.builtin_id()), (1, 4));
        assert_eq!(Status::from_builtin_id(7), None);
    }

    #[test]
    fn kinds_keep_the_old_semantics() {
        assert_eq!(StatusKind::of(Status::New), StatusKind::Open);
        assert_eq!(StatusKind::of(Status::WaitingOnVendor), StatusKind::Waiting);
        for k in StatusKind::ALL {
            assert_eq!(StatusKind::from_key(k.key()), Some(k));
            assert_eq!(StatusKind::of(k.base()), k, "a custom row's base is in its own kind");
            assert_eq!(k.is_active(), k.base().is_active());
        }
    }

    #[test]
    fn names_colours_and_pause_are_checked() {
        let all = builtin_rows();
        assert_eq!(validate_status(&input("  In progress ", StatusKind::Open), &all, None).unwrap(), "In progress");
        assert!(validate_status(&input("", StatusKind::Open), &all, None).unwrap_err().contains("name"));
        assert!(validate_status(&input(&"x".repeat(41), StatusKind::Open), &all, None).is_err());
        let mut bad = input("Pretty", StatusKind::Open);
        bad.colour = "#ff0000".into();
        assert!(validate_status(&bad, &all, None).unwrap_err().contains("colours"));
        assert!(validate_status(&input("open", StatusKind::Open), &all, None).unwrap_err().contains("already a status"));
        let mut pause = input("Parked", StatusKind::Closed);
        pause.pauses_sla = true;
        assert!(validate_status(&pause, &all, None).unwrap_err().contains("Only open and waiting"));
        // Editing a row may keep its own name.
        let own = all[1].clone();
        assert!(validate_status(&input("Open", StatusKind::Open), &all, Some(&own)).is_ok());
        // Built-in rows keep their kind and stay global; New never pauses.
        assert!(validate_status(&input("Open", StatusKind::Closed), &all, Some(&own)).unwrap_err().contains("built in"));
        let mut b = input("Open", StatusKind::Open);
        b.board_id = Some(2);
        assert!(validate_status(&b, &all, Some(&own)).unwrap_err().contains("every board"));
        let new = all[0].clone();
        let mut p = input("New", StatusKind::Open);
        p.pauses_sla = true;
        assert!(validate_status(&p, &all, Some(&new)).unwrap_err().contains("New always runs"));
    }

    #[test]
    fn a_name_can_repeat_on_different_boards_but_not_with_a_global_one() {
        let mut all = builtin_rows();
        all.push(st(10, "Triage", StatusKind::Open, Some(1)));
        let mut other = input("Triage", StatusKind::Open);
        other.board_id = Some(2);
        assert!(validate_status(&other, &all, None).is_ok(), "another board may reuse the name");
        other.board_id = Some(1);
        assert!(validate_status(&other, &all, None).is_err());
        other.board_id = None;
        assert!(validate_status(&other, &all, None).is_err(), "a global status would clash on board 1");
        // A retired row's name is free again.
        all[6].retired = true;
        assert!(validate_status(&other, &all, None).is_ok());
    }

    #[test]
    fn the_board_sees_global_rows_and_its_own_in_order() {
        let mut all = builtin_rows();
        let mut triage = st(10, "Triage", StatusKind::Open, Some(1));
        triage.position = 0;
        all.push(triage);
        all.push(st(11, "Other board", StatusKind::Open, Some(2)));
        let mut retired = st(12, "Gone", StatusKind::Open, None);
        retired.retired = true;
        all.push(retired);
        let names: Vec<String> = statuses_for_board(&all, 1).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Triage", "New", "Open", "Waiting on client", "Waiting on vendor", "Resolved", "Closed"]);
        assert!(!names.contains(&"Other board".into()) && !names.contains(&"Gone".into()));
    }

    #[test]
    fn moves_follow_the_base_lifecycle() {
        let all = builtin_rows();
        let (new, open, resolved, closed) = (&all[0], &all[1], &all[4], &all[5]);
        let mut custom = st(10, "In progress", StatusKind::Open, None);
        custom.base = Status::Open;
        let waiting = st(11, "Parts on order", StatusKind::Waiting, None);
        assert!(validate_status_move(new, &custom).is_ok());
        assert!(validate_status_move(&custom, open).is_ok(), "same base swaps freely");
        assert!(validate_status_move(&custom, &waiting).is_ok());
        assert!(validate_status_move(&custom, resolved).is_ok());
        assert!(validate_status_move(closed, &waiting).unwrap_err().contains("closed ticket cannot go straight to parts on order"));
        assert!(validate_status_move(closed, &custom).is_ok(), "reopening goes to open");
        assert!(validate_status_move(&custom, &custom).unwrap_err().contains("already in progress"));
        assert!(validate_status_move(open, &all[0]).is_err(), "nothing moves back to New");
    }

    #[test]
    fn resolve_and_close_use_the_boards_first_rows_of_each_kind() {
        let mut all = builtin_rows();
        let mut done = st(10, "Done", StatusKind::Resolved, Some(1));
        done.position = 0;
        all.push(done);
        let open = all[1].clone();
        let steps = resolve_close_rows(&all, 1, &open).unwrap();
        assert_eq!(steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Done", "Closed"], "the board's own first resolved row");
        let steps = resolve_close_rows(&all, 2, &open).unwrap();
        assert_eq!(steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Resolved", "Closed"], "another board has the global ones");
        assert_eq!(resolve_close_rows(&all, 1, &all[4]).unwrap().len(), 1);
        assert!(resolve_close_rows(&all, 1, &all[5]).unwrap_err().contains("already closed"));
        for s in all.iter_mut().filter(|s| s.kind == StatusKind::Closed) {
            s.retired = true;
        }
        assert!(resolve_close_rows(&all, 1, &open).unwrap_err().contains("no active closed status"));
    }

    #[test]
    fn retiring_needs_a_replacement_for_open_tickets_and_keeps_one_row_per_kind() {
        let mut all = builtin_rows();
        let custom = st(10, "In progress", StatusKind::Open, None);
        all.push(custom.clone());
        assert!(validate_status_retire(&custom, &all, 0, None).is_ok(), "unused: nothing to move");
        assert!(validate_status_retire(&custom, &all, 3, None).unwrap_err().contains("choose a replacement"));
        assert!(validate_status_retire(&custom, &all, 3, Some(&custom)).is_err());
        assert!(validate_status_retire(&custom, &all, 3, Some(&all[1])).is_ok());
        let closed = all[5].clone();
        assert!(validate_status_retire(&closed, &all, 0, None).unwrap_err().contains("last active closed"));
        let onboard = st(11, "Board only", StatusKind::Open, Some(1));
        let mut boarded = all.clone();
        boarded.push(onboard.clone());
        let mut r = st(12, "Else", StatusKind::Open, Some(2));
        boarded.push(r.clone());
        assert!(validate_status_retire(&onboard, &boarded, 1, Some(&r)).unwrap_err().contains("one board"));
        r.board_id = None;
        assert!(validate_status_retire(&onboard, &boarded, 1, Some(&r)).is_ok());
        let resolved_repl = all[4].clone();
        assert!(validate_status_retire(&custom, &all, 1, Some(&resolved_repl)).is_err(), "not into resolved or closed");
    }

    #[test]
    fn priorities_are_checked_ranked_and_retired_with_a_replacement() {
        let all: Vec<PriorityDef> = Priority::ALL
            .iter()
            .enumerate()
            .map(|(i, p)| PriorityDef { id: p.builtin_id(), name: p.label().into(), colour: "grey".into(), position: i as i64 + 1, retired: false, builtin: true })
            .collect();
        let inp = |n: &str| PriorityInput { name: n.into(), colour: "red".into() };
        assert_eq!(validate_priority(&inp(" Critical "), &all, None).unwrap(), "Critical");
        assert!(validate_priority(&inp("urgent"), &all, None).unwrap_err().contains("already a priority"));
        assert!(validate_priority(&inp("Urgent"), &all, Some(4)).is_ok());
        assert!(validate_priority(&inp(""), &all, None).is_err());
        assert!(priority_rank(1) > priority_rank(2), "position 1 sorts first");
        assert!(validate_priority_retire(&all[0], &all, 2, None).unwrap_err().contains("choose a replacement"));
        assert!(validate_priority_retire(&all[0], &all, 2, Some(&all[1])).is_ok());
        assert!(validate_priority_retire(&all[0], &all, 0, None).is_ok());
        let one = vec![all[0].clone()];
        assert!(validate_priority_retire(&one[0], &one, 0, None).unwrap_err().contains("at least one"));
    }

    #[test]
    fn a_priority_without_a_target_borrows_the_nearest_more_urgent_one() {
        let mk = |id, pos| PriorityDef { id, name: format!("P{id}"), colour: "grey".into(), position: pos, retired: false, builtin: false };
        let order = vec![mk(4, 1), mk(9, 2), mk(3, 3), mk(2, 4), mk(1, 5)];
        let has = |have: &'static [Id]| move |i: Id| have.contains(&i);
        assert_eq!(target_fallback(&order, 3, has(&[4, 3, 2, 1])), Some(3));
        assert_eq!(target_fallback(&order, 9, has(&[4, 3, 2, 1])), Some(4), "next more urgent");
        assert_eq!(target_fallback(&order, 4, has(&[2])), Some(2), "none above: the next below");
        assert_eq!(target_fallback(&order, 4, has(&[])), None);
        assert_eq!(target_fallback(&order, 77, has(&[1])), None);
    }
}
