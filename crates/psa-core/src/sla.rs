//! SLA policies and clocks. A policy holds a response and a resolution target per priority
//! and the business-hours calendar they count in. Which policy applies: the contract's,
//! else the board's, else the company default. The clocks are worked out from the ticket's
//! history of states, so a pause (waiting on the client, a waiting status) and a reopen
//! count the same however often they happen.

use crate::{Calendar, Id, Priority, PriorityDef, ReplyStatus, Status, Ts};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaTarget {
    /// The priority row (#77); the built-in rows are 1 to 4.
    pub priority_id: Id,
    /// Business minutes to the first response.
    pub response_min: i64,
    /// Business minutes to resolved.
    pub resolution_min: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlaPolicy {
    pub id: Id,
    pub name: String,
    pub calendar_id: Id,
    /// One per priority row.
    pub targets: Vec<SlaTarget>,
    pub retired: bool,
}

/// Longest target accepted: a year of business minutes.
pub const SLA_TARGET_MAX: i64 = 366 * 24 * 60;

impl SlaPolicy {
    /// The targets for a priority row; a row the policy has no target for (should not happen: the
    /// store fills one in) gets Normal's defaults.
    pub fn target(&self, priority_id: Id) -> SlaTarget {
        self.targets
            .iter()
            .copied()
            .find(|t| t.priority_id == priority_id)
            .unwrap_or_else(|| SlaTarget { priority_id, ..default_target(Priority::Normal) })
    }
}

/// The first version's fixed response targets, with resolution targets added; used for the
/// "Standard" policy every file starts with.
pub fn default_target(p: Priority) -> SlaTarget {
    let resolution_min = match p {
        Priority::Urgent => 4 * 60,
        Priority::High => 24 * 60,
        Priority::Normal => 3 * 24 * 60,
        Priority::Low => 10 * 24 * 60,
    };
    SlaTarget { priority_id: p.builtin_id(), response_min: p.response_target_min(), resolution_min }
}

/// Contract first, then board, then the company default. (Contracts come with billing.)
pub fn policy_for(contract: Option<Id>, board: Option<Id>, default: Id) -> Id {
    contract.or(board).unwrap_or(default)
}

/// One set of targets for every active priority row; `priorities` are the rows (retired ones are
/// skipped, a target for a retired row is kept but not required).
pub fn validate_policy(p: &SlaPolicy, priorities: &[PriorityDef]) -> Result<(), String> {
    crate::validate_name("policy", &p.name)?;
    let name_of = |id: Id| priorities.iter().find(|x| x.id == id).map(|x| x.name.clone()).unwrap_or_else(|| format!("priority {id}"));
    for pr in priorities.iter().filter(|x| !x.retired) {
        let n = p.targets.iter().filter(|t| t.priority_id == pr.id).count();
        if n != 1 {
            return Err(format!("Give the policy one set of targets for {} priority.", pr.name));
        }
    }
    for t in &p.targets {
        if !priorities.iter().any(|x| x.id == t.priority_id) {
            return Err(format!("{} is not a priority.", name_of(t.priority_id)));
        }
        for (what, v) in [("response", t.response_min), ("resolution", t.resolution_min)] {
            if v <= 0 {
                return Err(format!("{}: the {what} target must be more than zero.", name_of(t.priority_id)));
            }
            if v > SLA_TARGET_MAX {
                return Err(format!("{}: keep the {what} target under a year.", name_of(t.priority_id)));
            }
        }
        if t.resolution_min < t.response_min {
            return Err(format!("{}: resolving cannot be due before the first response.", name_of(t.priority_id)));
        }
    }
    Ok(())
}

/// "1d 4h", "2h 30m", "45m", "90" (minutes) to minutes of business time.
pub fn parse_duration(text: &str) -> Result<i64, String> {
    let t = text.trim().to_lowercase();
    let bad = || format!("\"{}\" is not a length of time. Write it like 45m, 4h, 2h 30m or 3d.", text.trim());
    if t.is_empty() {
        return Err(bad());
    }
    if t.chars().all(|c| c.is_ascii_digit()) {
        return t.parse().map_err(|_| bad());
    }
    let mut total = 0i64;
    let mut num = String::new();
    let mut any = false;
    for c in t.chars().filter(|c| !c.is_whitespace()) {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        let n: i64 = num.parse().map_err(|_| bad())?;
        num.clear();
        total += n * match c {
            'd' => 24 * 60,
            'h' => 60,
            'm' => 1,
            _ => return Err(bad()),
        };
        any = true;
    }
    if !num.is_empty() || !any {
        return Err(bad());
    }
    Ok(total)
}

// ---------------------------------------------------------------- clocks

/// A change in a ticket's state, from the status and reply-status histories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlaStateChange {
    pub at: Ts,
    pub status: Option<Status>,
    pub reply: Option<ReplyStatus>,
    /// With a status change: whether the new status row pauses the clock (#77). None reads the
    /// pause setting for the base status (older history lines carry no row).
    pub pauses: Option<bool>,
}

/// Which SLA clock a deadline belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlaKind {
    Response,
    Resolution,
}

/// The nearer of two running deadlines.
pub fn next_due(response_due: Option<Ts>, resolution_due: Option<Ts>) -> Option<(Ts, SlaKind)> {
    match (response_due, resolution_due) {
        (Some(a), Some(b)) if b < a => Some((b, SlaKind::Resolution)),
        (Some(a), _) => Some((a, SlaKind::Response)),
        (None, Some(b)) => Some((b, SlaKind::Resolution)),
        (None, None) => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockState {
    /// Counting now.
    Running,
    /// Stopped for now (waiting on the client, a waiting status); resumes later.
    Paused,
    /// Done: responded, or resolved.
    Met,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaClock {
    pub state: ClockState,
    pub target_min: i64,
    /// Business minutes counted so far (to the stop when met).
    pub used_min: i64,
    /// While running: the moment the target is (or was) reached. None otherwise, or when
    /// the calendar has no working time ahead.
    pub due_at: Option<Ts>,
    /// When it was met.
    pub met_at: Option<Ts>,
    /// More time used than the target allows.
    pub late: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaClocks {
    pub response: SlaClock,
    pub resolution: SlaClock,
}

// ---------------------------------------------------------------- pause per status (#30)

/// Which statuses pause the SLA clock. New always runs; Resolved and Closed always stop;
/// waiting on the client's reply always pauses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlaPause {
    pub statuses: Vec<Status>,
}

/// The statuses that can be set to pause.
pub const PAUSABLE: [Status; 3] = [Status::Open, Status::WaitingOnClient, Status::WaitingOnVendor];

impl Default for SlaPause {
    fn default() -> Self {
        SlaPause { statuses: vec![Status::WaitingOnClient, Status::WaitingOnVendor] }
    }
}

impl SlaPause {
    /// Stored as keys joined by commas.
    pub fn key(&self) -> String {
        PAUSABLE.iter().filter(|s| self.statuses.contains(s)).map(|s| s.key()).collect::<Vec<_>>().join(",")
    }
    pub fn from_key(s: &str) -> SlaPause {
        SlaPause { statuses: PAUSABLE.into_iter().filter(|p| s.split(',').any(|k| k.trim() == p.key())).collect() }
    }
    pub fn runs(&self, status: Status, reply: ReplyStatus) -> bool {
        let open = !matches!(status, Status::Resolved | Status::Closed);
        open && !self.statuses.contains(&status) && reply == ReplyStatus::WaitingOnUs
    }
}

pub fn validate_pause(p: &SlaPause) -> Result<(), String> {
    match p.statuses.iter().find(|s| !PAUSABLE.contains(s)) {
        Some(s) => Err(format!("{} cannot pause the clock: New always runs, Resolved and Closed always stop it.", s.label())),
        None => Ok(()),
    }
}

// ---------------------------------------------------------------- escalation levels (#30)

/// A board's manager and escalation email.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BoardManager {
    pub board_id: Id,
    pub manager_id: Option<Id>,
    pub email: String,
}

/// An escalation as lists show it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Escalation {
    pub id: Id,
    pub ticket_id: Id,
    pub reference: String,
    pub title: String,
    pub client: String,
    pub clock: SlaKind,
    pub level: i64,
    pub at: Ts,
    pub due_at: Option<Ts>,
    pub manager_id: Option<Id>,
    pub note: String,
    pub seen: bool,
}


/// Percent of the target at which a running clock escalates: level 1, 2 and 3.
pub const ESCALATION_PERCENTS: [i64; 3] = [70, 90, 110];

/// The levels (1 to 3) a running clock has reached. A met or paused clock escalates no further.
pub fn escalation_levels(c: &SlaClock) -> Vec<i64> {
    if c.state != ClockState::Running || c.target_min <= 0 {
        return vec![];
    }
    ESCALATION_PERCENTS.iter().enumerate().filter(|(_, p)| c.used_min * 100 >= **p * c.target_min).map(|(i, _)| i as i64 + 1).collect()
}

pub fn escalation_percent(level: i64) -> i64 {
    ESCALATION_PERCENTS[(level.clamp(1, 3) - 1) as usize]
}

impl SlaKind {
    pub fn key(self) -> &'static str {
        match self {
            SlaKind::Response => "response",
            SlaKind::Resolution => "resolution",
        }
    }
    pub fn from_key(s: &str) -> Option<SlaKind> {
        [SlaKind::Response, SlaKind::Resolution].into_iter().find(|k| k.key() == s)
    }
}

/// Both clocks of a ticket with the default pause (the waiting statuses).
pub fn sla_clocks(
    cal: &Calendar,
    target: SlaTarget,
    created: Ts,
    changes: &[SlaStateChange],
    first_response_at: Option<Ts>,
    now: Ts,
) -> SlaClocks {
    sla_clocks_with(&SlaPause::default(), cal, target, created, changes, first_response_at, now)
}

/// Both clocks of a ticket. `changes` may come in any order; equal times keep their order.
pub fn sla_clocks_with(
    pause: &SlaPause,
    cal: &Calendar,
    target: SlaTarget,
    created: Ts,
    changes: &[SlaStateChange],
    first_response_at: Option<Ts>,
    now: Ts,
) -> SlaClocks {
    // Segments [start, next start) with whether SLA time runs in them.
    let mut ch: Vec<&SlaStateChange> = changes.iter().filter(|c| c.at >= created).collect();
    ch.sort_by_key(|c| c.at);
    let (mut status, mut reply) = (Status::New, ReplyStatus::WaitingOnUs);
    let mut holds = pause.statuses.contains(&status);
    let runs = |status: Status, holds: bool, reply: ReplyStatus| status.is_active() && !holds && reply == ReplyStatus::WaitingOnUs;
    let mut segs: Vec<(Ts, bool)> = vec![(created, runs(status, holds, reply))];
    let mut resolved_at = None;
    for c in ch {
        if let Some(s) = c.status {
            if !status.is_active() && s.is_active() {
                resolved_at = None;
            }
            if status.is_active() && !s.is_active() {
                resolved_at = Some(c.at);
            }
            status = s;
            holds = c.pauses.unwrap_or_else(|| pause.statuses.contains(&s));
        }
        if let Some(r) = c.reply {
            reply = r;
        }
        segs.push((c.at, runs(status, holds, reply)));
    }
    if status.is_active() {
        resolved_at = None;
    }
    SlaClocks {
        response: clock(cal, target.response_min, &segs, first_response_at, now),
        resolution: clock(cal, target.resolution_min, &segs, resolved_at, now),
    }
}

fn clock(cal: &Calendar, target_min: i64, segs: &[(Ts, bool)], stop: Option<Ts>, now: Ts) -> SlaClock {
    let target = target_min * 60;
    // Count up to the stop when met, else up to now.
    let limit = stop.unwrap_or(now);
    let mut used = 0i64;
    let mut due_at = None;
    let mut running_now = false;
    for (i, &(start, runs)) in segs.iter().enumerate() {
        let next = segs.get(i + 1).map(|s| s.0);
        if stop.is_some_and(|s| start >= s) {
            break;
        }
        if !runs {
            continue;
        }
        // The last segment is open: it runs until the stop, or for ever.
        let seg_end = match (next, stop) {
            (Some(n), Some(s)) => Some(n.min(s)),
            (Some(n), None) => Some(n),
            (None, Some(s)) => Some(s),
            (None, None) => None,
        };
        if due_at.is_none() && used <= target {
            let left = target - used;
            let reach = cal.add_business_seconds(start, left);
            if let Some(r) = reach {
                if seg_end.is_none_or(|e| r <= e) {
                    due_at = Some(r);
                }
            }
        }
        let upto = seg_end.unwrap_or(now).min(limit);
        used += cal.business_seconds(start, upto);
        if seg_end.is_none() {
            running_now = true;
        }
    }
    let used_min = used / 60;
    match stop {
        Some(s) => SlaClock { state: ClockState::Met, target_min, used_min, due_at: None, met_at: Some(s), late: used > target },
        None if running_now => SlaClock {
            state: ClockState::Running,
            target_min,
            used_min,
            late: due_at.is_some_and(|d| d < now),
            due_at,
            met_at: None,
        },
        None => SlaClock { state: ClockState::Paused, target_min, used_min, due_at: None, met_at: None, late: used > target },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{builtin_priority_defs, WorkDay};

    const H: i64 = 3600;
    // Monday 2026-12-14 00:00 UTC.
    const MON: Ts = 1_797_206_400;

    fn office() -> Calendar {
        let d = Some(WorkDay { start_min: 9 * 60, end_min: 17 * 60 });
        Calendar { id: 2, name: "Office".into(), time_zone: "UTC".into(), week: vec![d, d, d, d, d, None, None], holidays: vec![], retired: false }
    }
    fn st(at: Ts, s: Status) -> SlaStateChange {
        SlaStateChange { at, status: Some(s), reply: None, pauses: None }
    }
    fn rp(at: Ts, r: ReplyStatus) -> SlaStateChange {
        SlaStateChange { at, status: None, reply: Some(r), pauses: None }
    }
    fn target(response_min: i64, resolution_min: i64) -> SlaTarget {
        SlaTarget { priority_id: Priority::High.builtin_id(), response_min, resolution_min }
    }

    #[test]
    fn next_due_is_the_nearer_running_clock() {
        assert_eq!(next_due(Some(5), Some(9)), Some((5, SlaKind::Response)));
        assert_eq!(next_due(Some(9), Some(5)), Some((5, SlaKind::Resolution)));
        assert_eq!(next_due(Some(5), Some(5)), Some((5, SlaKind::Response)));
        assert_eq!(next_due(None, Some(5)), Some((5, SlaKind::Resolution)));
        assert_eq!(next_due(None, None), None);
    }

    #[test]
    fn policy_order_is_contract_then_board_then_default() {
        assert_eq!(policy_for(Some(3), Some(2), 1), 3);
        assert_eq!(policy_for(None, Some(2), 1), 2);
        assert_eq!(policy_for(None, None, 1), 1);
    }

    #[test]
    fn default_targets_keep_the_first_versions_response_times() {
        for p in Priority::ALL {
            let t = default_target(p);
            assert_eq!(t.response_min, p.response_target_min());
            assert!(t.resolution_min > t.response_min);
        }
    }

    #[test]
    fn policy_validation_and_durations() {
        let mut p = SlaPolicy { id: 1, name: "Gold".into(), calendar_id: 1, targets: Priority::ALL.iter().map(|x| default_target(*x)).collect(), retired: false };
        assert!(validate_policy(&p, &builtin_priority_defs()).is_ok());
        p.targets[0].response_min = 0;
        assert!(validate_policy(&p, &builtin_priority_defs()).unwrap_err().contains("Urgent: the response target must be more than zero"));
        p.targets[0].response_min = 300;
        assert!(validate_policy(&p, &builtin_priority_defs()).unwrap_err().contains("before the first response"));
        p.targets.pop();
        assert!(validate_policy(&p, &builtin_priority_defs()).unwrap_err().contains("Low priority"));
        assert_eq!(parse_duration("45m"), Ok(45));
        assert_eq!(parse_duration("2h 30m"), Ok(150));
        assert_eq!(parse_duration("1d4h"), Ok(28 * 60));
        assert_eq!(parse_duration(" 90 "), Ok(90));
        assert_eq!(parse_duration("3D"), Ok(3 * 1440));
        for bad in ["", "h", "2x", "2h 30", "soon", "-5m"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn clocks_run_and_fall_due_in_business_time() {
        let cal = office();
        // Opened Monday 16:00; response 2h, resolution 8h business time.
        let c = sla_clocks(&cal, target(120, 480), MON + 16 * H, &[], None, MON + 16 * H + 30 * 60);
        assert_eq!(c.response.state, ClockState::Running);
        assert_eq!(c.response.used_min, 30);
        assert_eq!(c.response.due_at, Some(MON + 24 * H + 10 * H), "Tuesday 10:00");
        assert_eq!(c.resolution.due_at, Some(MON + 24 * H + 16 * H), "Tuesday 16:00");
        assert!(!c.response.late);
        // Overnight nothing counts; Tuesday 10:30 it is late.
        let c = sla_clocks(&cal, target(120, 480), MON + 16 * H, &[], None, MON + 24 * H + 8 * H);
        assert_eq!(c.response.used_min, 60);
        let c = sla_clocks(&cal, target(120, 480), MON + 16 * H, &[], None, MON + 24 * H + 10 * H + 1800);
        assert!(c.response.late);
    }

    #[test]
    fn the_response_clock_stops_at_the_first_response() {
        let cal = office();
        let open = MON + 9 * H;
        let c = sla_clocks(&cal, target(120, 480), open, &[st(open + 3 * H, Status::Open)], Some(open + 3 * H), open + 5 * H);
        assert_eq!(c.response.state, ClockState::Met);
        assert_eq!(c.response.met_at, Some(open + 3 * H));
        assert_eq!(c.response.used_min, 180);
        assert!(c.response.late, "three hours against two");
        assert_eq!(c.resolution.state, ClockState::Running);
        assert_eq!(c.resolution.used_min, 300);
    }

    #[test]
    fn waiting_on_the_client_pauses_and_resumes() {
        let cal = office();
        let open = MON + 9 * H;
        let ch = [rp(open + H, ReplyStatus::WaitingOnClient), rp(open + 5 * H, ReplyStatus::WaitingOnUs)];
        // While paused: one hour used, no deadline.
        let p = sla_clocks(&cal, target(120, 480), open, &ch[..1], None, open + 3 * H);
        assert_eq!(p.resolution.state, ClockState::Paused);
        assert_eq!(p.resolution.used_min, 60);
        assert_eq!(p.resolution.due_at, None);
        // Resumed at 14:00 with 7 hours left: 3 hours today, 4 tomorrow, due Tuesday 13:00.
        let r = sla_clocks(&cal, target(120, 480), open, &ch, None, open + 6 * H);
        assert_eq!(r.resolution.state, ClockState::Running);
        assert_eq!(r.resolution.used_min, 120);
        assert_eq!(r.resolution.due_at, Some(MON + 24 * H + 13 * H));
        // A waiting status pauses the same way.
        let w = sla_clocks(&cal, target(120, 480), open, &[st(open + H, Status::WaitingOnClient)], None, open + 6 * H);
        assert_eq!(w.resolution.state, ClockState::Paused);
        assert_eq!(w.resolution.used_min, 60);
    }

    #[test]
    fn resolving_stops_and_reopening_resumes() {
        let cal = office();
        let open = MON + 9 * H;
        let ch = [st(open + H, Status::Open), st(open + 2 * H, Status::Resolved)];
        let c = sla_clocks(&cal, target(60, 480), open, &ch, Some(open + H), open + 30 * H);
        assert_eq!(c.resolution.state, ClockState::Met);
        assert_eq!(c.resolution.met_at, Some(open + 2 * H));
        assert_eq!(c.resolution.used_min, 120);
        assert!(!c.resolution.late);
        // Reopened Tuesday 09:00: resumes with 6 hours left, due Tuesday 15:00.
        let mut ch2 = ch.to_vec();
        ch2.push(st(MON + 24 * H + 9 * H, Status::Open));
        let c = sla_clocks(&cal, target(60, 480), open, &ch2, Some(open + H), MON + 24 * H + 10 * H);
        assert_eq!(c.resolution.state, ClockState::Running);
        assert_eq!(c.resolution.used_min, 180);
        assert_eq!(c.resolution.due_at, Some(MON + 24 * H + 15 * H));
        // Closed straight from New: met at that moment.
        let c = sla_clocks(&cal, target(60, 480), open, &[st(open + 30 * 60, Status::Closed)], Some(open + 30 * 60), open + 99 * H);
        assert_eq!((c.response.state, c.resolution.state), (ClockState::Met, ClockState::Met));
    }

    #[test]
    fn a_breach_before_a_pause_keeps_its_due_time() {
        let cal = Calendar::always(1, "24/7");
        let open = MON;
        // Due after 1h; paused at 2h (already late); resumed at 5h: due stays at 1h, still late.
        let ch = [rp(open + 2 * H, ReplyStatus::WaitingOnClient), rp(open + 5 * H, ReplyStatus::WaitingOnUs)];
        let c = sla_clocks(&cal, target(60, 60), open, &ch, None, open + 6 * H);
        assert_eq!(c.resolution.due_at, Some(open + H));
        assert!(c.resolution.late);
        assert_eq!(c.resolution.used_min, 180);
        let paused = sla_clocks(&cal, target(60, 60), open, &ch[..1], None, open + 3 * H);
        assert_eq!(paused.resolution.state, ClockState::Paused);
        assert!(paused.resolution.late, "a paused clock past its target still reads late");
    }

    #[test]
    fn pause_per_status_is_a_setting() {
        let cal = Calendar::always(1, "24/7");
        let open = MON;
        let ch = [st(open + H, Status::WaitingOnVendor), st(open + 3 * H, Status::Open)];
        // Default: waiting on a vendor pauses.
        let d = sla_clocks(&cal, target(600, 600), open, &ch, None, open + 4 * H);
        assert_eq!(d.resolution.used_min, 120);
        let none = SlaPause { statuses: vec![] };
        assert_eq!(sla_clocks_with(&none, &cal, target(600, 600), open, &ch, None, open + 4 * H).resolution.used_min, 240, "vendor time counts");
        let open_pauses = SlaPause { statuses: vec![Status::Open] };
        let c = sla_clocks_with(&open_pauses, &cal, target(600, 600), open, &ch, None, open + 4 * H);
        assert_eq!((c.resolution.used_min, c.resolution.state), (180, ClockState::Paused), "New runs, vendor runs, Open pauses");
        // The client's reply always pauses.
        assert!(!none.runs(Status::Open, ReplyStatus::WaitingOnClient));
        assert!(!none.runs(Status::Resolved, ReplyStatus::WaitingOnUs));
        assert_eq!(SlaPause::from_key(&SlaPause::default().key()), SlaPause::default());
        assert_eq!(SlaPause::from_key(""), none);
        assert!(validate_pause(&SlaPause { statuses: vec![Status::New] }).unwrap_err().contains("New always runs"));
    }

    #[test]
    fn escalation_levels_at_70_90_and_110_percent_of_a_running_clock() {
        let cal = Calendar::always(1, "24/7");
        let at = |min: i64| sla_clocks(&cal, target(100, 1000), MON, &[], None, MON + min * 60).response;
        assert!(escalation_levels(&at(69)).is_empty());
        assert_eq!(escalation_levels(&at(70)), vec![1]);
        assert_eq!(escalation_levels(&at(95)), vec![1, 2]);
        assert_eq!(escalation_levels(&at(110)), vec![1, 2, 3]);
        let met = sla_clocks(&cal, target(100, 1000), MON, &[], Some(MON + 60), MON + 200 * 60).response;
        assert!(escalation_levels(&met).is_empty(), "a met clock does not escalate");
        assert_eq!(escalation_percent(2), 90);
    }

    #[test]
    fn the_due_time_does_not_depend_on_now() {
        let cal = office();
        let open = MON + 11 * H;
        let ch = [rp(open + H, ReplyStatus::WaitingOnClient), rp(open + 26 * H, ReplyStatus::WaitingOnUs)];
        let a = sla_clocks(&cal, target(120, 960), open, &ch, None, open + 27 * H).resolution.due_at;
        let b = sla_clocks(&cal, target(120, 960), open, &ch, None, open + 300 * H).resolution.due_at;
        assert_eq!(a, b);
        assert!(a.is_some());
    }
}
