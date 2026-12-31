//! Sign-in, the first-run wizard, Settings > Users and Settings > Roles (#46). The session lives
//! only here, on the Rust side: the screens never send who they are.

use super::*;

/// The signed-in person and what they may do (permission keys), for the screens to hide what
/// the role cannot use. The guard reads the roles again for every command.
#[derive(Serialize)]
pub(crate) struct Me {
    user: SignedIn,
    admin: bool,
    permissions: Vec<String>,
    role_names: Vec<String>,
    /// Their own email address (#62), or empty.
    email: String,
    /// Their own theme choice (#128): "system" or a theme id; none until they chose.
    theme: Option<String>,
    /// Whether they keep the menu collapsed to icons (#98).
    menu_collapsed: bool,
}

pub(crate) fn me_view(d: &Desk, user: SignedIn) -> R<Me> {
    let a = d.access_of(user.id)?;
    let held: Vec<Id> = d.users()?.into_iter().find(|u| u.id == user.id).map(|u| u.role_ids).unwrap_or_default();
    let role_names = d.roles()?.into_iter().filter(|r| held.contains(&r.id)).map(|r| r.name).collect();
    let email = d.user_email(user.id)?;
    let theme = d.my_theme(user.id)?;
    let menu_collapsed = d.menu_collapsed(user.id)?;
    Ok(Me { admin: a.admin, permissions: a.keys(), role_names, email, theme, menu_collapsed, user })
}

/// Someone already in the file the wizard can make the first administrator.
#[derive(Serialize)]
pub(crate) struct SetupPerson {
    id: Id,
    name: String,
    /// A username suggested from the name.
    username: String,
}

/// What the app shows before anything else: the wizard, the sign-in screen, or the app.
#[derive(Serialize)]
pub(crate) struct AuthState {
    needs_setup: bool,
    setup_people: Vec<SetupPerson>,
    me: Option<Me>,
    data_dir: String,
    startup_note: Option<String>,
}

pub(crate) fn auth_state(s: &Ctx) -> R<AuthState> {
    let who = s.session_user();
    let d = s.desk()?;
    let me = match who {
        Some(u) => d.current_user(u.id).ok().map(|u| me_view(&d, u)).transpose()?,
        None => None,
    };
    Ok(AuthState {
        needs_setup: d.needs_setup()?,
        setup_people: d.setup_people()?.into_iter().map(|t| SetupPerson { username: username_from_name(&t.name, t.id), id: t.id, name: t.name }).collect(),
        me,
        data_dir: s.data_dir.clone(),
        startup_note: s.startup_note.clone(),
    })
}

pub(crate) fn setup_first_admin(s: &Ctx, person: Option<Id>, name: String, username: String, password: String) -> R<Me> {
    let mut d = s.desk()?;
    let who = d.setup_first_admin(person, &name, &username, &password, now())?;
    s.set_session(Some(who.clone()));
    me_view(&d, who)
}

pub(crate) fn sign_in(s: &Ctx, username: String, password: String) -> R<Me> {
    let mut d = s.desk()?;
    let who = d.sign_in(&username, &password, now())?;
    s.set_session(Some(who.clone()));
    me_view(&d, who)
}

pub(crate) fn sign_out(s: &Ctx) -> R<()> {
    if let Some(u) = s.session_user() {
        s.set_session(None);
        s.desk()?.sign_out(u.id, now())?;
    }
    Ok(())
}

pub(crate) fn change_own_password(s: &Ctx, old: String, new: String) -> R<()> {
    let id = s.user_id()?;
    s.desk()?.change_own_password(id, &old, &new, now())
}

#[derive(Serialize)]
pub(crate) struct UserRowView {
    #[serde(flatten)]
    user: UserInfo,
    role_names: Vec<String>,
    /// "2026-12-14 06:38", or "Never".
    last_sign_in_text: String,
}

#[derive(Serialize)]
pub(crate) struct UsersView {
    users: Vec<UserRowView>,
    roles: Vec<RoleInfo>,
}

pub(crate) fn users(s: &Ctx) -> R<UsersView> {
    let d = s.desk()?;
    let roles = d.roles()?;
    let users = d
        .users()?
        .into_iter()
        .map(|u| UserRowView {
            role_names: roles.iter().filter(|r| u.role_ids.contains(&r.id)).map(|r| r.name.clone()).collect(),
            last_sign_in_text: u.last_sign_in.map(local).unwrap_or_else(|| "Never".into()),
            user: u,
        })
        .collect();
    Ok(UsersView { users, roles })
}

/// An optional email address (#62) checked before anything is saved, so a bad one saves nothing.
fn checked_email(email: &Option<String>) -> R<()> {
    match email.as_deref().map(str::trim) {
        Some(x) if !x.is_empty() => validate_address(x),
        _ => Ok(()),
    }
}

pub(crate) fn add_user(s: &Ctx, name: String, username: String, password: Option<String>, role_ids: Vec<Id>, email: Option<String>) -> R<Id> {
    let actor = s.user_id()?;
    checked_email(&email)?;
    let mut d = s.desk()?;
    let id = d.add_user(actor, &name, &username, password.as_deref(), &role_ids, now())?;
    if let Some(m) = email.filter(|m| !m.trim().is_empty()) {
        d.set_user_email(actor, id, &m, now())?;
    }
    Ok(id)
}

/// Name and roles; the email address too when it is sent (absent: left as it is).
pub(crate) fn update_user(s: &Ctx, id: Id, name: String, role_ids: Vec<Id>, email: Option<String>) -> R<()> {
    let actor = s.user_id()?;
    checked_email(&email)?;
    let mut d = s.desk()?;
    d.update_user(actor, id, &name, &role_ids, now())?;
    if let Some(m) = email {
        d.set_user_email(actor, id, &m, now())?;
    }
    Ok(())
}

/// Anyone signed in sets their own email address (#62).
pub(crate) fn set_own_email(s: &Ctx, email: String) -> R<String> {
    let id = s.user_id()?;
    s.desk()?.set_own_email(id, &email, now())?;
    Ok(if email.trim().is_empty() { "Your email address is removed.".into() } else { format!("Saved. Escalations for boards you manage go to {}.", email.trim()) })
}

pub(crate) fn set_user_active(s: &Ctx, id: Id, active: bool) -> R<()> {
    let actor = s.user_id()?;
    s.desk()?.set_user_active(actor, id, active, now())
}

pub(crate) fn set_user_password(s: &Ctx, id: Id, password: String) -> R<()> {
    let actor = s.user_id()?;
    s.desk()?.set_user_password(actor, id, &password, now())
}

#[derive(Serialize)]
pub(crate) struct RolesView {
    roles: Vec<RoleInfo>,
    catalog: PermissionCatalog,
}

pub(crate) fn roles(s: &Ctx) -> R<RolesView> {
    let mut catalog = permission_catalog();
    catalog.integrations = integration_perm_rows(s.srv);
    Ok(RolesView { roles: s.desk()?.roles()?, catalog })
}

pub(crate) fn save_role(s: &Ctx, id: Option<Id>, name: String, permissions: Vec<String>) -> R<Id> {
    let actor = s.user_id()?;
    s.desk()?.save_role(actor, id, &name, &permissions, now())
}

pub(crate) fn delete_role(s: &Ctx, id: Id) -> R<()> {
    let actor = s.user_id()?;
    s.desk()?.delete_role(actor, id, now())
}
