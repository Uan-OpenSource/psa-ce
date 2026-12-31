//! Tickets, boards, numbering, tags, calendars, SLA policies and work types: thin wrappers over the
//! desk (moved from the app shell for the team server, #28).

use super::*;

#[derive(Serialize)]
pub(crate) struct Boot {
    me: Me,
    /// Active people: who tickets can be assigned to.
    techs: Vec<Tech>,
    /// Every status and priority row, in order, retired ones flagged (#77): the pick lists read these.
    statuses: Vec<StatusDef>,
    priorities: Vec<PriorityDef>,
    replies: Vec<Choice<ReplyStatus>>,
    data_dir: String,
    startup_note: Option<String>,
    /// Ticket 42 in the company's numbering, for hints ("Search ... TIC-0042").
    example_ref: String,
}

pub(crate) fn boot(s: &Ctx) -> R<Boot> {
    let id = s.user_id()?;
    let d = s.desk()?;
    let user = d.current_user(id)?;
    Ok(Boot {
        me: me_view(&d, user)?,
        techs: d.techs()?,
        statuses: d.status_defs()?,
        priorities: d.priority_defs()?,
        replies: ReplyStatus::ALL.iter().map(|x| Choice { key: *x, label: x.label() }).collect(),
        data_dir: s.data_dir.clone(),
        startup_note: s.startup_note.clone(),
        example_ref: d.reference(42),
    })
}

#[derive(Serialize)]
pub(crate) struct TimerView {
    pub(crate) ticket_id: Id,
    pub(crate) reference: String,
    pub(crate) started_at: Ts,
}

#[derive(Serialize)]
pub(crate) struct HeaderView {
    counts: Option<QueueCounts>,
    clock: String,
    now: Ts,
    timer: Option<TimerView>,
    /// The signed-in person's unseen SLA escalations (#30).
    escalations: i64,
    /// Emails from unknown senders waiting to be sorted (#23), for people who may sort them.
    unsorted_mail: i64,
}

pub(crate) fn header(s: &Ctx) -> R<HeaderView> {
    let tickets = s.access()?.view(Area::Tickets);
    let sorts_mail = s.access()?.can(Permission::Can(Area::Tickets, Verb::Create));
    let tech = s.me()?;
    let d = s.desk()?;
    let t = now();
    let timer = match tech {
        Some(id) => match d.running_timer(id)? {
            Some(e) => Some(TimerView { ticket_id: e.ticket_id, reference: d.reference(d.ticket(e.ticket_id)?.number), started_at: e.started_at }),
            None => None,
        },
        None => None,
    };
    // Ticket counts only for people who may see tickets.
    let counts = if tickets { Some(d.counts(tech, t)?) } else { None };
    let escalations = match tech {
        Some(id) => d.unseen_escalations(id)?,
        None => 0,
    };
    let unsorted_mail = if sorts_mail { d.unsorted_count()? } else { 0 };
    Ok(HeaderView { counts, clock: local(t)[11..].to_string(), now: t, timer, escalations, unsorted_mail })
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AssigneeFilter {
    Anyone,
    Me,
    Unassigned,
    /// Tickets the signed-in person watches (#79).
    Watching,
}

/// The queue's filter as the screen holds it. "me" is resolved here, against the saved tech.
#[derive(Deserialize)]
pub(crate) struct QueueQuery {
    status_ids: Vec<Id>,
    client_id: Option<Id>,
    assignee: AssigneeFilter,
    text: String,
    board_id: Option<Id>,
    category_id: Option<Id>,
    tag: Option<String>,
    priority_id: Option<Id>,
    set: Option<TicketSet>,
    /// Which team's tickets (#79); older screens leave it out.
    #[serde(default)]
    team: TeamFilter,
}

#[derive(Deserialize, Clone, Copy, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TeamFilter {
    #[default]
    Any,
    /// Every team the signed-in person is in.
    Mine,
    NoTeam,
    Team(Id),
}

#[derive(Serialize)]
pub(crate) struct RowView {
    #[serde(flatten)]
    row: TicketRow,
    status_label: String,
    priority_label: String,
    /// "Us" or "Client": who answers next, short for the queue column.
    reply_short: &'static str,
    age: String,
    /// The nearer running SLA deadline: "Respond 2h 05m", "Resolve late 30m".
    sla: String,
    logged: String,
    updated: String,
    due: String,
    /// What the ticket's charges bill, "$85.00", or empty (#50).
    charges: String,
    billing_label: &'static str,
}

pub(crate) fn list_tickets(s: &Ctx, query: QueueQuery, sort: Sort, offset: i64, limit: i64) -> R<Page<RowView>> {
    let mine = s.me()?;
    let d = s.desk()?;
    let assignee = match query.assignee {
        AssigneeFilter::Me => Some(mine),
        AssigneeFilter::Unassigned => Some(None),
        AssigneeFilter::Anyone | AssigneeFilter::Watching => None,
    };
    let team = match query.team {
        TeamFilter::Any => None,
        TeamFilter::NoTeam => Some(TeamSel::NoTeam),
        TeamFilter::Team(id) => Some(TeamSel::Team(id)),
        TeamFilter::Mine => Some(TeamSel::Teams(match mine {
            Some(me) => d.teams_of(me)?,
            None => vec![],
        })),
    };
    let watching = if matches!(query.assignee, AssigneeFilter::Watching) { Some(mine.unwrap_or(-1)) } else { None };
    let f = TicketFilter {
        status_ids: query.status_ids,
        client_id: query.client_id,
        assignee,
        text: query.text,
        board_id: query.board_id,
        category_id: query.category_id,
        tag: query.tag,
        priority_id: query.priority_id,
        set: query.set,
        team,
        watching,
    };
    let t = now();
    let p = d.list_tickets(&f, sort, offset, limit, t)?;
    Ok(Page {
        total: p.total,
        offset: p.offset,
        rows: p
            .rows
            .into_iter()
            .map(|r| RowView {
                status_label: r.status.name.clone(),
                priority_label: r.priority.name.clone(),
                reply_short: match r.reply {
                    ReplyStatus::WaitingOnUs => "Us",
                    ReplyStatus::WaitingOnClient => "Client",
                },
                age: fmt_minutes(r.age_min),
                sla: sla_cell(r.sla_due_at, r.sla_kind, t),
                logged: if r.minutes_logged > 0 { fmt_minutes(r.minutes_logged) } else { String::new() },
                updated: short_local(r.updated_at, t),
                due: r.due_at.map(|x| short_local(x, t)).unwrap_or_default(),
                charges: if r.charges_total > 0 { fmt_money(r.charges_total) } else { String::new() },
                billing_label: r.billing.label(),
                row: r,
            })
            .collect(),
    })
}

#[derive(Serialize)]
pub(crate) struct EventView {
    kind: &'static str,
    when: String,
    who: String,
    title: String,
    body: String,
    internal: bool,
    running: bool,
    /// The reference of the merged ticket this item comes from (#80), or empty.
    from: String,
}

pub(crate) fn event_view(i: &TimelineItem) -> EventView {
    if let TimelineItem::FromMerged { reference, item } = i {
        let mut v = event_view(item);
        v.from = reference.clone();
        return v;
    }
    let who = |b: &Option<String>| b.clone().unwrap_or_default();
    match i {
        TimelineItem::Created { at, by } => EventView {
            kind: "created",
            when: local(*at),
            who: who(by),
            title: "Ticket created".into(),
            body: String::new(),
            internal: false,
            running: false,
            from: String::new(),
        },
        TimelineItem::Note { at, by, body, internal, update_kind } => EventView {
            kind: "note",
            when: local(*at),
            who: who(by),
            title: {
                let what = match (internal, by) {
                    (true, _) => "Internal note",
                    (false, Some(_)) => "Public reply",
                    (false, None) => "Client's reply",
                };
                match update_kind {
                    Some(k) => format!("{k} · {what}"),
                    None => what.into(),
                }
            },
            body: body.clone(),
            internal: *internal,
            running: false,
            from: String::new(),
        },
        TimelineItem::Status { at, by, from, to } => EventView {
            kind: "status",
            when: local(*at),
            who: who(by),
            title: format!("{} → {}", from.name, to.name),
            body: String::new(),
            internal: false,
            running: false,
            from: String::new(),
        },
        TimelineItem::Time { at, by, minutes, running, billable, note, work_type } => EventView {
            kind: "time",
            when: local(*at),
            who: by.clone(),
            title: format!(
                "{} {}, {}{}",
                if *running { "Timer running," } else { "Time" },
                fmt_minutes(*minutes),
                work_type.as_deref().unwrap_or("no type"),
                if *billable { ", billable" } else { ", not billable" }
            ),
            body: note.clone(),
            internal: false,
            running: *running,
            from: String::new(),
        },
        TimelineItem::Reply { at, by, to, .. } => EventView {
            kind: "reply",
            when: local(*at),
            who: who(by),
            title: format!("Now {}", to.label().to_lowercase()),
            body: String::new(),
            internal: false,
            running: false,
            from: String::new(),
        },
        TimelineItem::Assignment { at, by, field, text, .. } => EventView {
            kind: "assignment",
            when: local(*at),
            who: who(by),
            title: format!("{}: {text}", field.label()),
            body: String::new(),
            internal: false,
            running: false,
            from: String::new(),
        },
        TimelineItem::FromMerged { .. } => unreachable!("handled above"),
    }
}

#[derive(Serialize)]
pub(crate) struct TypeRowView {
    name: String,
    logged: String,
    billable: String,
}

#[derive(Serialize)]
pub(crate) struct DetailView {
    #[serde(flatten)]
    detail: TicketDetail,
    status_label: String,
    priority_label: String,
    /// The signed-in person watches this ticket (#79).
    watching: bool,
    reply_label: &'static str,
    /// Resolve and close is offered (not when already closed).
    can_resolve_close: bool,
    allowed: Vec<RowChoice>,
    created: String,
    updated: String,
    /// "Standard (Always (24/7))": the policy that applies and its calendar.
    policy_text: String,
    respond: String,
    resolve: String,
    logged: String,
    billable: String,
    /// Logged time per work type, formatted.
    by_type: Vec<TypeRowView>,
    /// Local "2026-12-15 17:00", or empty.
    due: String,
    /// The same for a datetime-local box.
    due_input: String,
    /// The satisfaction survey (#42) in a sentence: "Asked Pat Lee Dec 14; rated 4 of 5: ...".
    survey: String,
    survey_follow_up: Option<Id>,
    events: Vec<EventView>,
    now: Ts,
    /// The ticket's charges as shown (#50).
    charge_rows: Vec<charges::ChargeView>,
    billing_label: &'static str,
    /// "1h 05m of billable time is not charged or covered by a contract.", or empty.
    uncharged_text: String,
    /// The client's prepaid hours (#32), when it has any.
    prepaid: Option<prepaid::PrepaidView>,
}

pub(crate) fn ticket_detail(s: &Ctx, id: Id) -> R<DetailView> {
    let mine = s.me()?;
    let d = s.desk()?;
    let t = now();
    let det = d.ticket_detail(id, mine, t)?;
    let items = d.charge_items()?;
    let uncharged: i64 = det.uncharged.iter().map(|x| x.1).sum();
    Ok(DetailView {
        charge_rows: det.charges.iter().cloned().map(|c| charges::charge_view(&d, c, &items)).collect(),
        billing_label: det.billing.label(),
        uncharged_text: if uncharged > 0 { format!("{} of billable time is not charged or covered by a contract.", fmt_minutes(uncharged)) } else { String::new() },
        prepaid: prepaid::prepaid_view(&d, det.ticket.client_id)?,
        status_label: det.status.name.clone(),
        priority_label: det.priority.name.clone(),
        watching: mine.is_some_and(|me| det.watchers.iter().any(|w| w.tech_id == me)),
        reply_label: det.ticket.reply.label(),
        can_resolve_close: det.merged_into.is_none() && resolve_close_steps(det.ticket.status).is_ok(),
        allowed: det.allowed_next.iter().filter(|_| det.merged_into.is_none()).map(|x| RowChoice { key: x.id, label: x.name.clone(), colour: x.colour.clone() }).collect(),
        created: local(det.ticket.created_at),
        updated: local(det.ticket.updated_at),
        policy_text: format!("{} ({})", det.policy.name, det.calendar_name),
        respond: clock_text(&det.sla.response, t),
        resolve: clock_text(&det.sla.resolution, t),
        logged: fmt_minutes(det.minutes_logged),
        billable: fmt_minutes(det.billable_minutes),
        by_type: det
            .time_by_type
            .iter()
            .map(|x| TypeRowView { name: x.name.clone(), logged: fmt_minutes(x.minutes), billable: fmt_minutes(x.billable_minutes) })
            .collect(),
        due: det.ticket.due_at.map(local).unwrap_or_default(),
        due_input: det.ticket.due_at.map(input_local).unwrap_or_default(),
        events: det.timeline.iter().map(event_view).collect(),
        survey: match d.ticket_survey(id)? {
            Some(sv) => match sv.rating {
                Some(r) => format!(
                    "Survey: {} rated it {r} of 5 ({}){}",
                    sv.contact,
                    SCORE_WORDS[(r - 1).clamp(0, 4) as usize],
                    if sv.comment.is_empty() { ".".to_string() } else { format!(": \u{201c}{}\u{201d}", sv.comment) }
                ),
                None => format!("Survey: asked {} {}; no answer yet.", sv.contact, short_local(sv.sent_at, t)),
            },
            None => String::new(),
        },
        survey_follow_up: d.ticket_survey(id)?.and_then(|s| s.follow_up_ticket_id),
        detail: det,
        now: t,
    })
}

pub(crate) fn create_ticket(s: &Ctx, input: NewTicket) -> R<Id> {
    let by = s.me()?;
    let mut d = s.desk()?;
    d.create_ticket(&input, by, now())
}

pub(crate) fn add_note(s: &Ctx, ticket_id: Id, body: String, internal: bool) -> R<()> {
    let by = s.me()?;
    let mut d = s.desk()?;
    d.add_note(ticket_id, by, &body, internal, now())
}

pub(crate) fn resolve_and_close(s: &Ctx, ticket_id: Id, note: String) -> R<()> {
    let by = s.me()?;
    let mut d = s.desk()?;
    d.resolve_and_close(ticket_id, by, &note, now())
}

pub(crate) fn add_client_reply(s: &Ctx, ticket_id: Id, body: String) -> R<()> {
    s.desk()?.add_client_reply(ticket_id, &body, now())
}

pub(crate) fn set_reply(s: &Ctx, ticket_id: Id, reply: ReplyStatus) -> R<()> {
    let by = s.me()?;
    let mut d = s.desk()?;
    d.set_reply(ticket_id, reply, by, now())
}

pub(crate) fn move_status(s: &Ctx, ticket_id: Id, status_id: Id) -> R<()> {
    let by = s.me()?;
    let mut d = s.desk()?;
    d.move_to_status(ticket_id, status_id, by, now())
}

pub(crate) fn assign(s: &Ctx, ticket_id: Id, assignee: Option<Id>) -> R<()> {
    let by = s.me()?;
    s.desk()?.assign_by(ticket_id, assignee, by, now())
}

pub(crate) fn set_priority(s: &Ctx, ticket_id: Id, priority_id: Id) -> R<()> {
    s.desk()?.set_priority(ticket_id, priority_id, now())
}


/// Returns the sentence to show when starting this timer stopped another one.
pub(crate) fn start_timer(s: &Ctx, ticket_id: Id, work_type_id: Option<Id>) -> R<Option<String>> {
    let tech = s.user_id()?;
    let mut d = s.desk()?;
    Ok(d.start_timer(ticket_id, tech, work_type_id, now())?.map(|r| format!("Your timer on {r} was stopped and its time kept.")))
}

pub(crate) fn stop_timer(s: &Ctx) -> R<String> {
    let tech = s.user_id()?;
    let mut d = s.desk()?;
    let t = now();
    let e = d.stop_timer(tech, t, None, None)?;
    Ok(format!("Timer stopped: {} logged.", fmt_minutes(e.minutes(t))))
}

/// `billable` None takes the work type's default.
pub(crate) fn log_time(s: &Ctx, ticket_id: Id, minutes: i64, billable: Option<bool>, note: String, work_type_id: Option<Id>) -> R<()> {
    let tech = s.user_id()?;
    let mut d = s.desk()?;
    d.log_time(ticket_id, tech, minutes, billable, &note, work_type_id, now())
}

pub(crate) fn work_types(s: &Ctx) -> R<Vec<WorkType>> {
    s.desk()?.work_types()
}

pub(crate) fn add_work_type(s: &Ctx, name: String, billable: bool) -> R<Id> {
    s.desk()?.add_work_type(&name, billable)
}

pub(crate) fn update_work_type(s: &Ctx, id: Id, name: String, billable: bool) -> R<()> {
    s.desk()?.update_work_type(id, &name, billable)
}

pub(crate) fn set_work_type_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_work_type_retired(id, retired)
}

pub(crate) fn list_clients(s: &Ctx, text: String) -> R<Vec<ClientRow>> {
    s.desk()?.list_clients(&text)
}

pub(crate) fn contacts(s: &Ctx, client_id: Id) -> R<Vec<Contact>> {
    s.desk()?.contacts(client_id)
}

pub(crate) fn add_client(s: &Ctx, name: String, phone: String) -> R<Id> {
    s.desk()?.add_client(&name, &phone)
}

pub(crate) fn add_contact(s: &Ctx, client_id: Id, name: String, email: String, phone: String) -> R<Id> {
    s.desk()?.add_contact(client_id, &name, &email, &phone)
}

pub(crate) fn update_client(s: &Ctx, client_id: Id, name: String, phone: String) -> R<()> {
    s.desk()?.update_client(client_id, &name, &phone)
}

pub(crate) fn update_contact(s: &Ctx, contact_id: Id, client_id: Id, name: String, email: String, phone: String) -> R<()> {
    s.desk()?.update_contact(contact_id, client_id, &name, &email, &phone)
}

/// Boards and categories, retired ones included (the screens hide them in pickers).
#[derive(Serialize)]
pub(crate) struct BoardsView {
    boards: Vec<Board>,
    categories: Vec<Category>,
}

pub(crate) fn boards(s: &Ctx) -> R<BoardsView> {
    let d = s.desk()?;
    Ok(BoardsView { boards: d.boards()?, categories: d.categories()? })
}

pub(crate) fn add_board(s: &Ctx, name: String, default_priority_id: Id, default_tech_id: Option<Id>) -> R<Id> {
    s.desk()?.add_board(&name, default_priority_id, default_tech_id)
}

pub(crate) fn update_board(s: &Ctx, id: Id, name: String, default_priority_id: Id, default_tech_id: Option<Id>) -> R<()> {
    s.desk()?.update_board(id, &name, default_priority_id, default_tech_id)
}

pub(crate) fn set_board_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_board_retired(id, retired)
}

pub(crate) fn add_category(s: &Ctx, board_id: Id, parent_id: Option<Id>, name: String) -> R<Id> {
    s.desk()?.add_category(board_id, parent_id, &name)
}

pub(crate) fn rename_category(s: &Ctx, id: Id, name: String) -> R<()> {
    s.desk()?.rename_category(id, &name)
}

pub(crate) fn set_category_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_category_retired(id, retired)
}

pub(crate) fn set_board(s: &Ctx, ticket_id: Id, board_id: Id, category_id: Option<Id>) -> R<()> {
    s.desk()?.set_board(ticket_id, board_id, category_id, now())
}

#[derive(Serialize)]
pub(crate) struct NumberingView {
    numbering: TicketNumbering,
    next_number: i64,
    /// The next ticket's reference in this numbering.
    next_ref: String,
}

pub(crate) fn numbering(s: &Ctx) -> R<NumberingView> {
    let d = s.desk()?;
    let next = d.next_number()?;
    Ok(NumberingView { numbering: d.numbering().clone(), next_number: next, next_ref: d.reference(next) })
}

/// The core's verdict on a numbering while it is typed: the next reference, or the refusal.
pub(crate) fn preview_numbering(s: &Ctx, numbering: TicketNumbering) -> R<String> {
    validate_numbering(&numbering)?;
    Ok(numbering.format(s.desk()?.next_number()?))
}

pub(crate) fn set_numbering(s: &Ctx, numbering: TicketNumbering) -> R<()> {
    s.desk()?.set_numbering(&numbering)
}

/// `due` is the datetime-local box's text, or None to clear the due date.
pub(crate) fn set_due(s: &Ctx, ticket_id: Id, due: Option<String>) -> R<()> {
    let at = match due.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(text) => Some(parse_local_input(text)?),
    };
    s.desk()?.set_due(ticket_id, at, now())
}

pub(crate) fn add_tag(s: &Ctx, ticket_id: Id, tag: String) -> R<String> {
    s.desk()?.add_tag(ticket_id, &tag, now())
}

pub(crate) fn remove_tag(s: &Ctx, ticket_id: Id, tag: String) -> R<()> {
    s.desk()?.remove_tag(ticket_id, &tag, now())
}

pub(crate) fn tags(s: &Ctx) -> R<Vec<TagCount>> {
    s.desk()?.all_tags()
}

#[derive(Serialize)]
pub(crate) struct CalendarView {
    calendar: Calendar,
    /// The week as the form shows it ("08:00").
    days: Vec<DayForm>,
    /// Working time in an ordinary week, "45h 00m".
    weekly: String,
}

/// A calendar as the Settings form sends it: times as typed, checked by the core.
#[derive(Deserialize)]
pub(crate) struct CalendarForm {
    id: Option<Id>,
    name: String,
    time_zone: String,
    days: Vec<DayForm>,
    holidays: Vec<String>,
}

impl CalendarForm {
    fn to_calendar(&self) -> R<Calendar> {
        let c = Calendar {
            id: self.id.unwrap_or(0),
            name: self.name.clone(),
            time_zone: self.time_zone.trim().to_string(),
            week: parse_week(&self.days)?,
            holidays: self.holidays.iter().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).collect(),
            retired: false,
        };
        validate_calendar(&c)?;
        Ok(c)
    }
}

pub(crate) fn calendars(s: &Ctx) -> R<Vec<CalendarView>> {
    Ok(s.desk()?
        .calendars()?
        .into_iter()
        .map(|c| CalendarView {
            days: c.week.iter().map(|d| DayForm::from_day(*d)).collect(),
            weekly: format!("{}h {:02}m", c.weekly_minutes() / 60, c.weekly_minutes() % 60),
            calendar: c,
        })
        .collect())
}

pub(crate) fn time_zones(_s: &Ctx) -> R<Vec<&'static str>> {
    Ok(time_zone_names())
}

pub(crate) fn save_calendar(s: &Ctx, form: CalendarForm) -> R<Id> {
    let c = form.to_calendar()?;
    let mut d = s.desk()?;
    match form.id {
        Some(id) => d.update_calendar(&c).map(|_| id),
        None => d.add_calendar(&c),
    }
}

pub(crate) fn set_calendar_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_calendar_retired(id, retired)
}

/// Business time between two local times by the form's calendar (unsaved edits included).
pub(crate) fn try_calendar(_s: &Ctx, form: CalendarForm, from: String, to: String) -> R<String> {
    let c = form.to_calendar()?;
    let (a, b) = (parse_local_input(&from)?, parse_local_input(&to)?);
    if b <= a {
        return Err("Choose an end after the start.".into());
    }
    Ok(format!("{} of business time ({} on the clock)", fmt_minutes(c.business_minutes(a, b)), fmt_minutes((b - a) / 60)))
}

/// A policy's targets as the form shows them ("4h", "1d").
#[derive(Serialize, Deserialize)]
pub(crate) struct TargetForm {
    priority_id: Id,
    /// The row's name, for the form's label (not read back).
    #[serde(default)]
    priority_name: String,
    response: String,
    resolution: String,
}

#[derive(Serialize)]
pub(crate) struct PolicyView {
    policy: SlaPolicy,
    targets: Vec<TargetForm>,
    calendar_name: String,
    /// Boards that use it by name.
    boards: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct PoliciesView {
    policies: Vec<PolicyView>,
    default_id: Id,
}

#[derive(Deserialize)]
pub(crate) struct PolicyForm {
    id: Option<Id>,
    name: String,
    calendar_id: Id,
    targets: Vec<TargetForm>,
}

pub(crate) fn sla_policies(s: &Ctx) -> R<PoliciesView> {
    let d = s.desk()?;
    let boards = d.boards()?;
    let cals = d.calendars()?;
    let names: HashMap<Id, String> = d.priority_defs()?.into_iter().map(|p| (p.id, p.name)).collect();
    let policies = d
        .sla_policies()?
        .into_iter()
        .map(|p| PolicyView {
            targets: p
                .targets
                .iter()
                .map(|t| TargetForm { priority_id: t.priority_id, priority_name: names.get(&t.priority_id).cloned().unwrap_or_default(), response: fmt_minutes(t.response_min), resolution: fmt_minutes(t.resolution_min) })
                .collect(),
            calendar_name: cals.iter().find(|c| c.id == p.calendar_id).map(|c| c.name.clone()).unwrap_or_default(),
            boards: boards.iter().filter(|b| b.sla_policy_id == Some(p.id)).map(|b| b.name.clone()).collect(),
            policy: p,
        })
        .collect();
    Ok(PoliciesView { policies, default_id: d.default_policy()? })
}

pub(crate) fn save_policy(s: &Ctx, form: PolicyForm) -> R<Id> {
    let mut targets = vec![];
    for t in &form.targets {
        let read = |text: &str, what: &str| parse_duration(text).map_err(|e| format!("{} {what}: {e}", if t.priority_name.is_empty() { format!("Priority {}", t.priority_id) } else { t.priority_name.clone() }));
        targets.push(SlaTarget { priority_id: t.priority_id, response_min: read(&t.response, "response")?, resolution_min: read(&t.resolution, "resolution")? });
    }
    let p = SlaPolicy { id: form.id.unwrap_or(0), name: form.name, calendar_id: form.calendar_id, targets, retired: false };
    let mut d = s.desk()?;
    match form.id {
        Some(id) => d.update_policy(&p).map(|_| id),
        None => d.add_policy(&p),
    }
}

pub(crate) fn set_policy_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_policy_retired(id, retired)
}

pub(crate) fn set_default_policy(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.set_default_policy(id)
}

pub(crate) fn set_board_policy(s: &Ctx, board_id: Id, policy_id: Option<Id>) -> R<()> {
    s.desk()?.set_board_policy(board_id, policy_id)
}
