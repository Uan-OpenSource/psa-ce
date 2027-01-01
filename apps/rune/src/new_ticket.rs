//! New ticket: find the client, then the rest. What is left on "board default" is decided by the
//! server from the board.

use crate::backend::Ask;
use crate::data::ClientRow;
use crate::theme::*;
use crate::ticket::{Boot, Named};
use crate::widgets::{input_box, pick};
use crate::{Screen, State};
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, auto_grow, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Contact {
    pub id: i64,
    pub name: String,
    pub email: String,
}

#[derive(Deserialize, Clone)]
pub struct Board {
    pub id: i64,
    pub name: String,
    pub default_tech_id: Option<i64>,
    pub default_priority_id: i64,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Category {
    pub id: i64,
    pub board_id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone, Default)]
pub struct Boards {
    pub boards: Vec<Board>,
    pub categories: Vec<Category>,
}

#[derive(Deserialize, Clone)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub title: String,
    pub description: String,
    pub board_id: Option<i64>,
    pub category_id: Option<i64>,
    pub priority_id: Option<i64>,
    pub checklist_ids: Vec<i64>,
    pub retired: bool,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Assign {
    #[default]
    BoardDefault,
    Unassigned,
    Tech(i64),
}

#[derive(Default)]
pub struct Form {
    pub client_text: TextEdit,
    pub matches: Vec<ClientRow>,
    /// The match Enter would take.
    pub highlight: usize,
    pub client: Option<ClientRow>,
    pub contacts: Vec<Contact>,
    pub contact: Option<i64>,
    pub title: TextEdit,
    pub board: Option<i64>,
    pub category: Option<i64>,
    /// None takes the board's default.
    pub priority: Option<i64>,
    pub assign: Assign,
    pub description: TextEdit,
    pub boards: Boards,
    pub templates: Vec<Template>,
    pub checklists: Vec<Named>,
    pub template: Option<i64>,
    /// Where Cancel goes.
    pub back: Screen,
}

pub fn open(s: &mut State, tx: &mut Tx) {
    s.new_ticket = Form::default();
    crate::shell::open(s, Screen::NewTicket);
    tx.focus_when_shown("nt-client", false);
}

/// The form with `client` already chosen, to come back to the client page.
pub fn open_for(s: &mut State, client: ClientRow, tx: &mut Tx) {
    s.new_ticket = Form { back: Screen::Clients, ..Default::default() };
    crate::shell::open(s, Screen::NewTicket);
    choose_client(s, client, tx);
    tx.focus_when_shown("nt-title", false);
}

pub fn load(s: &mut State) {
    s.ask("boot", json!({}), |s, boot: Boot| (s.lists.techs, s.lists.priorities) = (boot.techs, boot.priorities));
    s.ask("boards", json!({}), |s, boards: Boards| s.new_ticket.boards = boards);
    // A role that may not see these gets an empty list, and no Template row.
    if s.me.as_ref().is_some_and(|m| m.can("tickets.create")) {
        s.ask("ticket_templates", json!({}), |s, t: Vec<Template>| s.new_ticket.templates = t);
        s.ask("checklist_templates", json!({}), |s, c: Vec<Named>| s.new_ticket.checklists = c);
    }
    find(s);
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    s.new_ticket.back = Screen::Queue;
    let boot: Boot = ask.get("boot", json!({}))?;
    (s.lists.techs, s.lists.priorities) = (boot.techs, boot.priorities);
    s.new_ticket.boards = ask.get("boards", json!({}))?;
    s.new_ticket.templates = ask.get("ticket_templates", json!({}))?;
    s.new_ticket.checklists = ask.get("checklist_templates", json!({}))?;
    s.new_ticket.matches = ask.get("list_clients", json!({ "text": "" }))?;
    Ok(())
}

fn find(s: &mut State) {
    let text = s.new_ticket.client_text.text.clone();
    s.ask("list_clients", json!({ "text": text }), move |s, matches: Vec<ClientRow>| {
        // Ignore the answer to letters that have since changed.
        if s.new_ticket.client_text.text == text {
            s.new_ticket.matches = matches;
            s.new_ticket.highlight = 0;
        }
    });
}

fn typed_client(s: &mut State) {
    let f = &mut s.new_ticket;
    if f.client.as_ref().is_some_and(|c| c.name == f.client_text.text) {
        return;
    }
    (f.client, f.contact) = (None, None);
    f.contacts.clear();
    find(s);
}

fn choose_client(s: &mut State, client: ClientRow, tx: &mut Tx) {
    let id = client.id;
    s.new_ticket.client_text = TextEdit::new(client.name.clone());
    s.new_ticket.client = Some(client);
    s.new_ticket.contact = None;
    s.new_ticket.contacts.clear();
    s.ask("contacts", json!({ "clientId": id }), move |s, contacts: Vec<Contact>| {
        if s.new_ticket.client.as_ref().is_some_and(|c| c.id == id) {
            s.new_ticket.contacts = contacts;
        }
    });
    tx.focus("nt-title", false);
}

fn client_keys(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    let f = &mut s.new_ticket;
    if f.client.is_some() || f.matches.is_empty() {
        return false;
    }
    match e.key {
        Key::Down => f.highlight = (f.highlight + 1).min(f.matches.len() - 1),
        Key::Up => f.highlight = f.highlight.saturating_sub(1),
        _ => return false,
    }
    tx.scroll_into_view(format!("client-{}", f.matches[f.highlight].id));
    true
}

fn use_template(s: &mut State, id: Option<i64>) {
    let f = &mut s.new_ticket;
    f.template = id;
    let Some(t) = f.templates.iter().find(|t| Some(t.id) == id) else { return };
    f.title = TextEdit::new(t.title.clone());
    f.description = TextEdit::new(t.description.clone());
    f.board = t.board_id.or(f.board);
    f.category = t.category_id;
    f.priority = t.priority_id;
}

/// The chosen board, or the first one in use.
fn board(f: &Form) -> Option<&Board> {
    let mut active = f.boards.boards.iter().filter(|b| !b.retired);
    let first = active.clone().next();
    active.find(|b| Some(b.id) == f.board).or(first)
}

fn save(s: &mut State) {
    if s.saving {
        return;
    }
    s.saving = true;
    s.error = None;
    let f = &s.new_ticket;
    let assign = match f.assign {
        Assign::BoardDefault => json!("board_default"),
        Assign::Unassigned => json!("unassigned"),
        Assign::Tech(id) => json!({ "tech": id }),
    };
    let input = json!({
        "client_id": f.client.as_ref().map_or(0, |c| c.id),
        "contact_id": f.contact,
        "title": f.title.text.clone(),
        "priority_id": f.priority,
        "assign": assign,
        "description": f.description.text.clone(),
        "board_id": board(f).map(|b| b.id),
        "category_id": f.category,
    });
    let checklists = f.templates.iter().find(|t| Some(t.id) == f.template).map(|t| t.checklist_ids.clone()).unwrap_or_default();
    let (cmd, args): (&str, Value) = if checklists.is_empty() {
        ("create_ticket", json!({ "input": input }))
    } else {
        ("create_ticket_with_checklists", json!({ "input": input, "checklists": checklists }))
    };
    s.ask(cmd, args, |s, id: i64| {
        s.saving = false;
        // Back from the new ticket goes to where the form was opened from.
        s.screen = s.new_ticket.back;
        crate::ticket::open(s, id);
    });
}

fn line(label: &str, value: El, p: &Pal) -> El {
    row().key(format!("line-{label}")).w_full().gap(12.0).child(row().w(90.0).min_w(90.0).h(28.0).items_center().child(t(label, BODY, p.muted))).child(col().w(0.0).grow(1.0).shrink().gap(4.0).child(value))
}

fn client(f: &Form, p: &Pal) -> El {
    let input = text_input(&f.client_text, BODY).key("nt-client").label("Client".to_string()).color(p.ink).placeholder("Type to find a client".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.new_ticket.client_text)
        .on_input_change(|s: &mut State, _: &mut Tx| typed_client(s))
        .on_input_key(client_keys)
        .on_submit(|s: &mut State, tx: &mut Tx| {
            if s.new_ticket.client.is_none()
                && let Some(c) = s.new_ticket.matches.get(s.new_ticket.highlight).cloned()
            {
                choose_client(s, c, tx);
            }
        });
    let mut out = col().w_full().gap(4.0).child(input_box(input, p).w_full());
    if f.client.is_none() {
        let rows = f.matches.iter().enumerate().map(|(i, c)| {
            let picked = c.clone();
            row().key(format!("client-{}", c.id)).w_full().h(24.0).min_h(24.0).px(8.0).gap(8.0).items_center().fill(if i == f.highlight { p.sel } else { p.panel })
                .hover_fill(p.sunk).cursor(Cursor::Pointer).focusable(true).role("button").label(c.name.clone())
                .child(row().w(0.0).grow(1.0).shrink().child(cut(c.name.clone(), BODY, p.ink)))
                .child(t(format!("{} open", c.open_tickets), BODY, p.muted))
                .on_press(move |s: &mut State, tx: &mut Tx| choose_client(s, picked.clone(), tx))
        });
        let none = f.matches.is_empty().then(|| row().px(8.0).h(24.0).items_center().child(t("No client by that name.", BODY, p.muted)));
        // Eight rows show; the rest are scrolled to.
        out = out.child(col().key("client-matches").w_full().max_h(194.0).radius(5.0).border(1.0, p.line).scroll(ScrollSpec::default()).children(rows).children(none));
    }
    out
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let f = &s.new_ticket;
    let none = |text: &str| vec![(text.to_string(), None::<i64>)];

    let contact_text = |c: &Contact| if c.email.is_empty() { c.name.clone() } else { format!("{} ({})", c.name, c.email) };
    let no_contact = if f.client.is_some() { "No contact" } else { "Choose a client first" };
    let contact = f.contacts.iter().find(|c| Some(c.id) == f.contact).map(contact_text).unwrap_or_else(|| no_contact.into());
    let mut contacts = none(no_contact);
    contacts.extend(f.contacts.iter().map(|c| (contact_text(c), Some(c.id))));
    let contact = pick(s, layer, "nt-contact", "Contact", contact, contacts, p, |s, v| s.new_ticket.contact = v);

    let templates: Vec<&Template> = f.templates.iter().filter(|t| !t.retired).collect();
    let template = (!templates.is_empty()).then(|| {
        let chosen = templates.iter().find(|t| Some(t.id) == f.template);
        let mut options = none("None");
        options.extend(templates.iter().map(|t| (t.name.clone(), Some(t.id))));
        let pick = pick(s, layer, "nt-template", "Template", chosen.map(|t| t.name.clone()).unwrap_or_else(|| "None".into()), options, p, use_template);
        let with: Vec<&str> = chosen.iter().flat_map(|t| &t.checklist_ids).filter_map(|id| f.checklists.iter().find(|c| c.id == *id)).map(|c| c.name.as_str()).collect();
        let with = (!with.is_empty()).then(|| t(format!("With {}", with.join(", ")), BODY, p.muted).wrap());
        line("Template", col().w_full().gap(4.0).child(pick).children(with), p)
    });

    let title = text_input(&f.title, BODY).key("nt-title").label("Title".to_string()).color(p.ink).single_line()
        .on_edit(|s: &mut State| &mut s.new_ticket.title).on_submit(|s: &mut State, _: &mut Tx| save(s));

    let chosen = board(f);
    let boards = f.boards.boards.iter().filter(|b| !b.retired).map(|b| (b.name.clone(), b.id)).collect();
    let board_pick = pick(s, layer, "nt-board", "Board", chosen.map(|b| b.name.clone()).unwrap_or_default(), boards, p, |s, v| {
        s.new_ticket.board = Some(v);
        s.new_ticket.category = None;
    });
    // Active categories of the board, subcategories after their parent and marked.
    let retired = |id: Option<i64>| f.boards.categories.iter().any(|c| Some(c.id) == id && c.retired);
    let categories: Vec<(String, Option<i64>)> = f.boards.categories.iter()
        .filter(|c| chosen.is_some_and(|b| b.id == c.board_id) && !c.retired && !retired(c.parent_id))
        .map(|c| (if c.parent_id.is_some() { format!("   › {}", c.name) } else { c.name.clone() }, Some(c.id)))
        .collect();
    let category = f.boards.categories.iter().find(|c| Some(c.id) == f.category).map(|c| c.name.clone()).unwrap_or_else(|| "No category".into());
    let mut options = none("No category");
    options.extend(categories);
    let category = pick(s, layer, "nt-category", "Category", category, options, p, |s, v| s.new_ticket.category = v);

    let priority_name = |id: i64| s.lists.priorities.iter().find(|x| x.id == id).map(|x| x.name.clone()).unwrap_or_default();
    let by_board = format!("Board default ({})", chosen.map(|b| priority_name(b.default_priority_id)).unwrap_or_default());
    let priority = f.priority.map(priority_name).unwrap_or_else(|| by_board.clone());
    let mut options = none(&by_board);
    options.extend(s.lists.priorities.iter().filter(|x| !x.retired).map(|x| (x.name.clone(), Some(x.id))));
    let priority = pick(s, layer, "nt-priority", "Priority", priority, options, p, |s, v| s.new_ticket.priority = v);

    let tech = |id: i64| {
        let mine = s.me.as_ref().is_some_and(|m| m.user.id == id);
        s.lists.techs.iter().find(|x| x.id == id).map(|x| if mine { format!("{} (me)", x.name) } else { x.name.clone() }).unwrap_or_default()
    };
    let default_tech = chosen.and_then(|b| b.default_tech_id).map(tech).filter(|n| !n.is_empty()).unwrap_or_else(|| "nobody".into());
    let by_board = format!("Board default ({default_tech})");
    let assignee = match f.assign {
        Assign::BoardDefault => by_board.clone(),
        Assign::Unassigned => "Unassigned".into(),
        Assign::Tech(id) => tech(id),
    };
    let mut options = vec![(by_board, Assign::BoardDefault), ("Unassigned".to_string(), Assign::Unassigned)];
    options.extend(s.lists.techs.iter().map(|x| (tech(x.id), Assign::Tech(x.id))));
    let assignee = pick(s, layer, "nt-assignee", "Assignee", assignee, options, p, |s, v| s.new_ticket.assign = v);

    let description = text_input(&f.description, BODY).key("nt-description").label("Description".to_string()).color(p.ink)
        .placeholder("The problem as reported (saved as the first public note)".to_string(), p.muted)
        .w_full().min_h(88.0).return_inserts_newline(true)
        .on_edit(|s: &mut State| &mut s.new_ticket.description).on_submit(|s: &mut State, _: &mut Tx| save(s));
    let description = col().w_full().px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(auto_grow(description, 5, 10));

    let pair = |a: El, label: &str, b: El| row().w_full().gap(10.0).items_center().child(a.w(0.0).grow(1.0).shrink()).child(t(label, BODY, p.muted)).child(b.w(0.0).grow(1.0).shrink());
    let form = col().w(720.0).padding(16.0).gap(10.0)
        .child(line("Client", client(f, p), p))
        .child(line("Contact", contact, p))
        .children(template)
        .child(line("Title", input_box(title, p).w_full(), p))
        .child(line("Board", pair(board_pick, "Category", category), p))
        .child(line("Priority", pair(priority, "Assignee", assignee), p))
        .child(line("Description", description, p))
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .child(row().key("buttons").w_full().gap(8.0).child(row().grow(1.0))
            .child(button("nt-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| crate::shell::open(s, s.new_ticket.back)))
            .child(button("nt-create", "Create ticket", true, p).h(28.0).on_press(save)));
    let head = row().w_full().h(48.0).min_h(48.0).px(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line).child(t("New ticket", TITLE, p.ink));
    col().w_full().h_full()
        .child(head)
        .child(col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(form))
}
