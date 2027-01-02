use crate::data::{Auth, Me, Person};
use crate::theme::*;
use crate::State;
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde_json::json;

#[derive(Default)]
pub struct Form {
    /// The server has said whether this is a first run. Until then no box is drawn.
    pub known: bool,
    /// Nobody has a password yet: make the first administrator instead of signing in.
    pub first_run: bool,
    /// People already in the file (the sample ones) the administrator can be.
    pub people: Vec<Person>,
    /// Which of them; none is someone new.
    pub person: Option<i64>,
    pub name: TextEdit,
    pub username: TextEdit,
    pub password: TextEdit,
    /// The first administrator's password typed a second time.
    pub confirm: TextEdit,
    /// Why the data file did not open.
    pub note: Option<String>,
    /// PSA Live (#130): its file did not open, so there is nobody to be and nothing to set up.
    /// Work done now would not be saved.
    pub refused: bool,
    /// The first administrator has just been made: the page that says so is up.
    pub welcome: bool,
    /// Others in the file cannot sign in yet.
    others: bool,
}

pub fn choose(s: &mut State, person: &Person) {
    s.signin.person = Some(person.id);
    s.signin.name = TextEdit::new(person.name.clone());
    s.signin.username = TextEdit::new(person.username.clone());
}

fn someone_new(s: &mut State) {
    s.signin.person = None;
    s.signin.name = TextEdit::default();
    s.signin.username = TextEdit::default();
}

/// Asks whether to sign in or to make the first administrator.
pub fn start(s: &mut State) {
    s.ask("auth_state", json!({}), |s, auth: Auth| {
        s.signin.known = true;
        s.signin.refused = auth.startup_note.is_some() && auth.needs_setup && auth.setup_people.is_empty();
        s.signin.note = auth.startup_note;
        if auth.needs_setup && !s.signin.refused {
            s.signin.first_run = true;
            if let Some(person) = auth.setup_people.first() {
                choose(s, person);
            }
            s.signin.people = auth.setup_people;
        }
    });
}

fn signed_in(s: &mut State, me: Me) {
    (s.system_theme, s.light) = chosen(me.theme.as_deref());
    s.me = Some(me);
    s.signin = Default::default();
    crate::shell::open(s, s.screen);
}

fn made_admin(s: &mut State, me: Me) {
    (s.system_theme, s.light) = chosen(me.theme.as_deref());
    s.me = Some(me);
    let others = s.signin.people.len() > usize::from(s.signin.person.is_some());
    s.signin = Form { welcome: true, others, ..Default::default() };
}

fn leave_welcome(s: &mut State, users: bool) {
    s.signin = Default::default();
    if users {
        crate::shell::open(s, crate::Screen::Settings);
        crate::settings::open_users(s);
    } else {
        crate::shell::open(s, crate::Screen::Dashboard);
    }
}

/// "You are the administrator": how the others get in.
pub fn welcome_view(s: &State, me: &Me, p: &Pal) -> El {
    let how = if s.signin.others {
        "Everyone else in this file keeps their name on the work they did, but cannot sign in until they have a password and the right roles: set them in Settings, Users."
    } else {
        "Add the people who work with you in Settings, Users, each with a password and a role."
    };
    let card = col().key("welcome-card").w(420.0).gap(12.0).padding(20.0).radius(8.0).fill(p.panel).border(1.0, p.line)
        .child(t("You are the administrator", TITLE, p.ink))
        .child(t(format!("Signed in as {} ({}).", me.user.name, me.user.username), BODY, p.ink).key("who").wrap())
        .child(t(how, BODY, p.muted).key("how").wrap())
        .child(row().key("welcome-buttons").w_full().gap(8.0)
            .child(button("welcome-users", "Open Settings, Users", true, p).on_press(|s: &mut State| leave_welcome(s, true)))
            .child(button("welcome-dashboard", "Go to the dashboard", false, p).on_press(|s: &mut State| leave_welcome(s, false))));
    col().w_full().h_full().items_center().justify_center().fill(p.bg).child(card)
}

fn submit(s: &mut State) {
    s.error = None;
    let username = s.signin.username.text.clone();
    let password = s.signin.password.text.clone();
    if s.signin.first_run {
        if password != s.signin.confirm.text {
            s.error = Some("The two passwords are not the same.".to_string());
            return;
        }
        let args = json!({ "person": s.signin.person, "name": s.signin.name.text.clone(), "username": username, "password": password });
        s.ask("setup_first_admin", args, made_admin);
    } else {
        s.ask("sign_in", json!({ "username": username, "password": password }), signed_in);
    }
}

fn field(label: &str, input: El, p: &Pal) -> El {
    col().key(format!("field-{label}")).gap(4.0).child(t(label, SMALL, p.muted)).child(row().h(32.0).px(10.0).items_center().radius(5.0).fill(p.bg).border(1.0, p.line).child(input.w(0.0).grow(1.0).shrink()))
}

/// While the data opens; the sample data takes a few seconds to make.
pub fn opening(p: &Pal) -> El {
    col().key("opening").w_full().h_full().items_center().justify_center().gap(12.0).fill(p.bg)
        .child(crate::logo::lockup(30.0, p.light))
        .child(t("Opening…", BODY, p.muted))
}

/// `under` says where the data is (`team`), below the card.
pub fn view(s: &State, p: &Pal, under: Option<El>) -> El {
    if s.signin.refused {
        let note = s.signin.note.as_deref().unwrap_or_default();
        return col().w_full().h_full().items_center().justify_center().fill(p.bg).child(col().w(520.0).child(banner(note, true, p)));
    }
    let name = text_input(&s.signin.username, BODY).key("username").label("Username".to_string()).color(p.ink).single_line()
        .on_edit(|s: &mut State| &mut s.signin.username).on_submit(|s: &mut State, _: &mut Tx| submit(s));
    let password = text_input(&s.signin.password, BODY).key("password").label("Password".to_string()).color(p.ink).single_line().secure()
        .on_edit(|s: &mut State| &mut s.signin.password).on_submit(|s: &mut State, _: &mut Tx| submit(s));
    let confirm = text_input(&s.signin.confirm, BODY).key("confirm").label("Password again".to_string()).color(p.ink).single_line().secure()
        .on_edit(|s: &mut State| &mut s.signin.confirm).on_submit(|s: &mut State, _: &mut Tx| submit(s));
    let first = s.signin.first_run;
    let full_name = text_input(&s.signin.name, BODY).key("name").label("Your name".to_string()).color(p.ink).single_line()
        .on_edit(|s: &mut State| &mut s.signin.name).on_submit(|s: &mut State, _: &mut Tx| submit(s));
    let people = row().key("people").w_full().gap(6.0).flex_wrap().children(s.signin.people.iter().map(|person| {
        let chosen = s.signin.person == Some(person.id);
        let picked = person.clone();
        button(format!("person-{}", person.id), &person.name, chosen, p).on_press(move |s: &mut State| choose(s, &picked))
    })).child(button("person-new", "Someone new", s.signin.person.is_none(), p).on_press(someone_new));
    // With nobody in the file (PSA Live) there is nobody to choose between.
    let choosing = first && !s.signin.people.is_empty();
    let card = col().key("signin-card").w(320.0).gap(12.0).padding(20.0).radius(8.0).fill(p.panel).border(1.0, p.line)
        .child(row().key("logo").child(crate::logo::lockup(30.0, p.light)))
        .children(first.then(|| t("Make the first administrator.", BODY, p.muted).key("intro")))
        .children(choosing.then(|| t("Who are you", SMALL, p.muted).key("who")))
        .children(choosing.then_some(people))
        .children((first && s.signin.person.is_none()).then(|| field("Your name", full_name, p)))
        .child(field("Username", name, p))
        .child(field("Password", password, p))
        .children(first.then(|| field("Password again", confirm, p)))
        .child(button("signin", if first { "Create administrator" } else { "Sign in" }, true, p).on_press(submit))
        .children(s.signin.note.as_deref().map(|e| banner(e, true, p)))
        .children(s.error.as_deref().map(|e| banner(e, true, p)));
    // The space above and below the card is shared equally, so what is under it never moves it.
    col().w_full().h_full().items_center().fill(p.bg)
        .child(col().key("above").h(0.0).grow(1.0))
        .child(card)
        .child(col().key("under").w(360.0).h(0.0).grow(1.0).items_center().gap(6.0).child(row().h(8.0)).children(under))
}
