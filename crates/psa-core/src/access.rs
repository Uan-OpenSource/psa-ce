//! Users, roles and permissions (#46). A permission is the unit; a role is a named bundle of
//! permissions the firm defines; a person holds one or more roles and their permissions add
//! up. The Admin role holds every permission without listing any and cannot be edited.
//!
//! Permissions are an area of the app with a verb (view, create, edit, delete) plus four named
//! actions. Only the verbs some command uses exist for an area (time is history, so it has no
//! edit or delete; settings change only through "change settings"); the grid shows the others
//! as not applicable.

use crate::integrations::{connector_label, intern_connector_id, IntegrationVerb};
use crate::Id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Tickets,
    /// Clients and their contacts and locations.
    Clients,
    Time,
    /// Charges on tickets and pending charges (#50).
    Charges,
    /// Services, contracts, templates, billing cycles and tax regions.
    Contracts,
    /// Recurring tickets (#53), ticket templates and checklists (#54).
    TicketSetup,
    Invoices,
    Payments,
    /// Money figures on the dashboard and the money panel of a client's page.
    DashboardMoney,
    Settings,
    /// Users and roles.
    Users,
    /// The Reports screen (#36); the Revenue report also needs Money figures.
    Reports,
    /// Assets and asset types (#37).
    Assets,
    /// The Patch panel on a client's page: missing updates and vulnerabilities from Action1 (#25).
    Patch,
    /// Per-node billing (#67): node types, the mapping from the RMM, node counts and snapshots.
    Nodes,
    /// Quotes (#41): drafts, versions, sending, the client's answer and converting.
    Quotes,
    /// The schedule and dispatch board (#40): booking techs onto tickets, visits, time off.
    Schedule,
    /// Projects and tasks (#39): phases, tasks, estimates, milestones and templates.
    Projects,
    /// Automations and workflows (#76): rules, their order, the run log and the dry run.
    Automations,
    /// Templates (#78): the wording and layout of invoice, quote and credit note PDFs and of every email.
    Templates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verb {
    View,
    Create,
    Edit,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    FinalizeInvoice,
    RecordPayment,
    /// Credit notes against finalized invoices (#34).
    IssueCreditNotes,
    /// Set, change or clear the expiry date of a client's credit on account (#83).
    ManageCreditExpiry,
    /// Merge a duplicate ticket into another of the same client (#80).
    MergeTickets,
    /// Create, rename, retire teams and choose who is in them (#79).
    ManageTeams,
    /// Set the minimum, rounding, per-visit minimum and required note of time per work type or charge item (#84).
    ManageTimeRules,
    /// See what time and products cost us: cost rates per tech and the Profit report (#81).
    SeeCosts,
    /// Set each person's hourly cost rate from a date (#81).
    SetCostRates,
    /// See everyone's running timers and stop one with a note (#60).
    ManageTimers,
    /// Approve or return other people's submitted timesheets (#29).
    ApproveTimesheets,
    /// Account codes, export batches and their files (#27).
    ExportAccounts,
    /// Import assets from CSV or Excel files, and undo the last import (#68).
    ImportAssets,
    ChangeSettings,
    ManageUsers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Permission {
    Can(Area, Verb),
    Do(Action),
    /// A connector's own permission (#70): its id from the registry and view, change or run.
    Integration(&'static str, IntegrationVerb),
}

impl Area {
    pub const ALL: [Area; 20] = [
        Area::Tickets,
        Area::Clients,
        Area::Time,
        Area::Charges,
        Area::Contracts,
        Area::TicketSetup,
        Area::Invoices,
        Area::Payments,
        Area::DashboardMoney,
        Area::Settings,
        Area::Users,
        Area::Reports,
        Area::Assets,
        Area::Patch,
        Area::Nodes,
        Area::Quotes,
        Area::Schedule,
        Area::Projects,
        Area::Automations,
        Area::Templates,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Area::Tickets => "tickets",
            Area::Clients => "clients",
            Area::Time => "time",
            Area::Charges => "charges",
            Area::Contracts => "contracts",
            Area::TicketSetup => "ticket_setup",
            Area::Invoices => "invoices",
            Area::Payments => "payments",
            Area::DashboardMoney => "dashboard_money",
            Area::Settings => "settings",
            Area::Users => "users",
            Area::Reports => "reports",
            Area::Assets => "assets",
            Area::Patch => "patch",
            Area::Nodes => "nodes",
            Area::Quotes => "quotes",
            Area::Schedule => "schedule",
            Area::Projects => "projects",
            Area::Automations => "automations",
            Area::Templates => "templates",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Area::Tickets => "Tickets",
            Area::Clients => "Clients and contacts",
            Area::Time => "Time",
            Area::Charges => "Charges",
            Area::Contracts => "Contracts and billing setup",
            Area::TicketSetup => "Ticket setup",
            Area::Invoices => "Invoices",
            Area::Payments => "Payments and money owed",
            Area::DashboardMoney => "Money figures",
            Area::Settings => "Settings",
            Area::Users => "Users and roles",
            Area::Reports => "Reports",
            Area::Assets => "Assets",
            Area::Patch => "Patch status",
            Area::Nodes => "Node billing",
            Area::Quotes => "Quotes",
            Area::Schedule => "Schedule",
            Area::Projects => "Projects",
            Area::Automations => "Automations",
            Area::Templates => "Templates",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Area::Tickets => "The queue, ticket pages, notes, status, assignment",
            Area::Clients => "Clients, contacts, locations and client notes",
            Area::Time => "Timers and logged time (always your own); viewing time totals",
            Area::Charges => "Charges on tickets (labour, trip charges, parts) and pending charges",
            Area::Contracts => "Services, contracts, templates, billing cycles, tax regions and unbilled time",
            Area::TicketSetup => "Recurring tickets, ticket templates and checklists",
            Area::Invoices => "Drafts, lines, invoice PDFs",
            Area::Payments => "Payments on invoices and the money owed list",
            Area::DashboardMoney => "The dashboard's Money section and the money panel on a client's page",
            Area::Settings => "Looking at the company settings (boards, SLA, numbering, our company)",
            Area::Users => "Looking at users and roles",
            Area::Reports => "Tickets, SLA and utilisation reports (Revenue also needs Money figures), and saving them as PDF or CSV",
            Area::Assets => "Clients' assets (computers, servers, network devices) and asset types; edit includes the types",
            Area::Patch => "The Patch panel on a client's page: missing critical updates and open vulnerabilities from Action1 (read-only)",
            Area::Nodes => "Node types and the mapping from the RMM, node counts by type, the snapshots behind per-node invoice lines; edit includes typing a month's count",
            Area::Quotes => "Quotes for clients: drafts and versions (create, edit), sending, recording the client's answer and converting an accepted quote (edit), throwing a draft away (delete)",
            Area::Schedule => "The schedule and dispatch board: booking people onto tickets, on-site visits and time off (create), moving them and setting working hours (edit), removing them (delete); iCal export",
            Area::Automations => "Rules that act when tickets change: looking at them, their run log and the dry run (view); writing, ordering, switching and deleting them (edit)",
            Area::Templates => "The wording and layout of invoice, quote and credit note PDFs and of every email the PSA sends: looking at them, previewing and their version history (view); changing, resetting and restoring them (edit)",
            Area::Projects => "Projects and their phases and tasks: new projects and templates (create), changing them, task status and working a task as a ticket (edit), removing tasks and phases (delete); invoicing a milestone also needs Invoices: create",
        }
    }
    /// The verbs some command uses for this area.
    pub fn verbs(self) -> &'static [Verb] {
        use Verb::*;
        match self {
            Area::Tickets | Area::Clients | Area::Assets => &[View, Create, Edit],
            Area::Time => &[View, Create],
            Area::Charges | Area::Contracts | Area::Invoices | Area::TicketSetup | Area::Quotes | Area::Schedule | Area::Projects => &[View, Create, Edit, Delete],
            Area::Payments | Area::DashboardMoney | Area::Settings | Area::Users | Area::Reports | Area::Patch => &[View],
            Area::Nodes | Area::Automations | Area::Templates => &[View, Edit],
        }
    }
}

impl Verb {
    pub const ALL: [Verb; 4] = [Verb::View, Verb::Create, Verb::Edit, Verb::Delete];
    pub fn key(self) -> &'static str {
        match self {
            Verb::View => "view",
            Verb::Create => "create",
            Verb::Edit => "edit",
            Verb::Delete => "delete",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Verb::View => "View",
            Verb::Create => "Create",
            Verb::Edit => "Edit",
            Verb::Delete => "Delete",
        }
    }
}

impl Action {
    pub const ALL: [Action; 15] = [Action::FinalizeInvoice, Action::RecordPayment, Action::IssueCreditNotes, Action::ManageCreditExpiry, Action::MergeTickets, Action::ManageTeams, Action::ManageTimeRules, Action::SeeCosts, Action::SetCostRates, Action::ManageTimers, Action::ApproveTimesheets, Action::ExportAccounts, Action::ImportAssets, Action::ChangeSettings, Action::ManageUsers];
    pub fn key(self) -> &'static str {
        match self {
            Action::FinalizeInvoice => "finalize_invoice",
            Action::RecordPayment => "record_payment",
            Action::IssueCreditNotes => "issue_credit_notes",
            Action::ManageCreditExpiry => "manage_credit_expiry",
            Action::MergeTickets => "merge_tickets",
            Action::ManageTeams => "manage_teams",
            Action::ManageTimeRules => "manage_time_rules",
            Action::SeeCosts => "see_costs",
            Action::SetCostRates => "set_cost_rates",
            Action::ManageTimers => "manage_timers",
            Action::ApproveTimesheets => "approve_timesheets",
            Action::ExportAccounts => "export_accounts",
            Action::ImportAssets => "import_assets",
            Action::ChangeSettings => "change_settings",
            Action::ManageUsers => "manage_users",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Action::FinalizeInvoice => "Finalize invoices",
            Action::RecordPayment => "Record payments",
            Action::IssueCreditNotes => "Issue credit notes",
            Action::ManageCreditExpiry => "Set credit expiry",
            Action::MergeTickets => "Merge tickets",
            Action::ManageTeams => "Manage teams",
            Action::ManageTimeRules => "Manage time rules",
            Action::SeeCosts => "See costs",
            Action::SetCostRates => "Set cost rates",
            Action::ManageTimers => "See and stop everyone's timers",
            Action::ApproveTimesheets => "Approve timesheets",
            Action::ExportAccounts => "Export to accounting",
            Action::ImportAssets => "Assets: import",
            Action::ChangeSettings => "Change settings",
            Action::ManageUsers => "Manage users and roles",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Action::FinalizeInvoice => "Give a draft its number; it can never change after",
            Action::RecordPayment => "Record money received against an invoice; apply credit on account",
            Action::IssueCreditNotes => "Credit a finalized invoice with a numbered credit note; it can never change after",
            Action::ManageCreditExpiry => "Set, change or clear the date a client's credit on account expires (every change is kept)",
            Action::ManageTeams => "Create, rename and retire teams and choose who is in them (Settings > Teams)",
            Action::SeeCosts => "See what time and products cost: each person's cost rate (Settings > Cost rates) and Reports > Profit. Technicians never see cost rates",
            Action::SetCostRates => "Set a person's hourly cost rate from a date; the history is kept (Settings > Cost rates)",
            Action::ManageTimeRules => "Set the minimum time, rounding, minimum per visit and required note for a work type or charge item (Settings > Time rules)",
            Action::MergeTickets => "Merge a duplicate ticket into another of the same client; the merged ticket is closed and points to the survivor, and it cannot be undone",
            Action::ManageTimers => "The list of everyone's running timers; stopping someone else's with a note, which is logged",
            Action::ApproveTimesheets => "See submitted timesheets; approve one (its time is locked for good) or return it with a note",
            Action::ExportAccounts => "Account codes; export batches of invoices, credit notes and payments as CSV or for Nummly",
            Action::ImportAssets => "Import assets from a CSV or Excel file (adds and updates many at once), and undo the last import",
            Action::ChangeSettings => "Boards, business hours, SLA, work types, numbering, our company",
            Action::ManageUsers => "Add people, set passwords, deactivate, give roles, edit roles",
        }
    }
}

impl Permission {
    /// Every permission there is, in grid order.
    pub fn all() -> Vec<Permission> {
        let mut v: Vec<Permission> = Area::ALL.iter().flat_map(|a| a.verbs().iter().map(move |v| Permission::Can(*a, *v))).collect();
        v.extend(Action::ALL.iter().map(|a| Permission::Do(*a)));
        v
    }
    /// "tickets.view", "action.finalize_invoice": how it is stored and sent to the screens.
    pub fn key(self) -> String {
        match self {
            Permission::Can(a, v) => format!("{}.{}", a.key(), v.key()),
            Permission::Do(a) => format!("action.{}", a.key()),
            Permission::Integration(id, v) => format!("integration.{id}.{}", v.key()),
        }
    }
    pub fn from_key(s: &str) -> Option<Permission> {
        if let Some(rest) = s.strip_prefix("integration.") {
            let (id, verb) = rest.rsplit_once('.')?;
            if !crate::integrations::valid_connector_id(id) {
                return None;
            }
            return Some(Permission::Integration(intern_connector_id(id), IntegrationVerb::from_key(verb)?));
        }
        Permission::all().into_iter().find(|p| p.key() == s)
    }
    /// "Invoices: create", "Finalize invoices".
    pub fn label(self) -> String {
        match self {
            Permission::Can(a, v) => format!("{}: {}", a.label(), v.label().to_lowercase()),
            Permission::Do(a) => a.label().to_string(),
            Permission::Integration(id, v) => format!("{}: {}", connector_label(id), v.label()),
        }
    }
}

/// What a signed-in person may do, worked out from their roles on every command.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Access {
    /// Holds the Admin role: every permission.
    pub admin: bool,
    pub perms: BTreeSet<Permission>,
}

impl Access {
    pub fn admin() -> Access {
        Access { admin: true, perms: BTreeSet::new() }
    }
    pub fn of(perms: impl IntoIterator<Item = Permission>) -> Access {
        Access { admin: false, perms: perms.into_iter().collect() }
    }
    pub fn can(&self, p: Permission) -> bool {
        self.admin || self.perms.contains(&p)
    }
    pub fn view(&self, a: Area) -> bool {
        self.can(Permission::Can(a, Verb::View))
    }
    pub fn keys(&self) -> Vec<String> {
        if self.admin {
            let mut all: Vec<String> = Permission::all().into_iter().map(Permission::key).collect();
            for id in crate::integrations::registered_connectors() {
                all.extend(IntegrationVerb::ALL.iter().map(|v| Permission::Integration(id, *v).key()));
            }
            all
        } else {
            self.perms.iter().map(|p| p.key()).collect()
        }
    }
    /// A sentence for a refusal.
    pub fn require(&self, p: Permission) -> Result<(), String> {
        if self.can(p) {
            Ok(())
        } else {
            Err(refusal(p))
        }
    }
}

pub fn refusal(p: Permission) -> String {
    format!("Your role does not allow this. It needs the permission \"{}\"; ask an administrator.", p.label())
}

/// The roles every new file starts with (ids 1 to 4). Admin holds everything without rows.
pub const ADMIN_ROLE: Id = 1;

pub fn starting_roles() -> Vec<(Id, &'static str, Vec<Permission>)> {
    use Action::*;
    use Area::*;
    use Permission::{Can, Do};
    use Verb::*;
    let all = Permission::all();
    let manager: Vec<Permission> = all.iter().copied().filter(|p| !matches!(p, Do(ManageUsers) | Do(ChangeSettings))).collect();
    let technician = vec![
        Can(Tickets, View),
        Can(Tickets, Create),
        Can(Tickets, Edit),
        Do(MergeTickets),
        Can(Clients, View),
        Can(Clients, Create),
        Can(Clients, Edit),
        Can(Time, View),
        Can(Time, Create),
        Can(Charges, View),
        Can(Charges, Create),
        Can(Charges, Delete),
        Can(TicketSetup, View),
        Can(Assets, View),
        Can(Assets, Create),
        Can(Assets, Edit),
        Can(Patch, View),
        Can(Schedule, View),
        Can(Schedule, Create),
        Can(Schedule, Edit),
        Can(Projects, View),
        Can(Projects, Edit),
    ];
    let mut finance = vec![Can(Clients, View), Can(Time, View), Can(Payments, View), Can(DashboardMoney, View), Can(Reports, View), Can(Assets, View), Can(Nodes, View), Can(Nodes, Edit), Do(FinalizeInvoice), Do(RecordPayment), Do(IssueCreditNotes), Do(ManageCreditExpiry), Do(ExportAccounts), Do(SeeCosts), Do(SetCostRates)];
    finance.push(Can(Projects, View));
    finance.push(Can(Templates, View));
    for v in Verb::ALL {
        finance.push(Can(Quotes, v));
        finance.push(Can(Contracts, v));
        finance.push(Can(Invoices, v));
        finance.push(Can(Charges, v));
    }
    vec![(ADMIN_ROLE, "Admin", vec![]), (2, "Manager", manager), (3, "Technician", technician), (4, "Finance", finance)]
}

/// The role a person who was a tech before sign-in existed gets.
pub const TECHNICIAN_ROLE: Id = 3;

// ---------------------------------------------------------------- what the screens see

/// The signed-in person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignedIn {
    pub id: Id,
    pub name: String,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserInfo {
    pub id: Id,
    pub name: String,
    pub username: String,
    pub active: bool,
    /// False: cannot sign in until someone with "manage users" sets a password.
    pub has_password: bool,
    pub role_ids: Vec<Id>,
    /// Their own email address (#62), or empty. Escalations go here first.
    pub email: String,
    pub last_sign_in: Option<crate::Ts>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RoleInfo {
    pub id: Id,
    pub name: String,
    /// The Admin role: every permission, cannot be edited or deleted.
    pub admin: bool,
    /// Permission keys ("tickets.view"); every key for Admin.
    pub permissions: Vec<String>,
    /// Active people holding it.
    pub users: i64,
}

/// One row of the roles grid: an area and the permission key for each verb it has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AreaRow {
    pub key: String,
    pub label: String,
    pub hint: String,
    /// View, create, edit, delete: the permission key, or None when no command uses it.
    pub cells: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionRow {
    pub key: String,
    pub label: String,
    pub hint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PermissionCatalog {
    pub verbs: Vec<String>,
    pub areas: Vec<AreaRow>,
    pub actions: Vec<ActionRow>,
    /// View, Change settings, Run now: the connectors' own columns (#70).
    pub integration_verbs: Vec<String>,
    /// One row per registered connector (filled in by the server from its registry).
    pub integrations: Vec<IntegrationPermRow>,
}

/// One connector's row in the roles grid (#70): view, change settings and run now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IntegrationPermRow {
    pub key: String,
    pub label: String,
    pub hint: String,
    pub cells: Vec<String>,
}

pub fn permission_catalog() -> PermissionCatalog {
    PermissionCatalog {
        verbs: Verb::ALL.iter().map(|v| v.label().to_string()).collect(),
        areas: Area::ALL
            .iter()
            .map(|a| AreaRow {
                key: a.key().into(),
                label: a.label().into(),
                hint: a.hint().into(),
                cells: Verb::ALL.iter().map(|v| a.verbs().contains(v).then(|| Permission::Can(*a, *v).key())).collect(),
            })
            .collect(),
        actions: Action::ALL.iter().map(|a| ActionRow { key: Permission::Do(*a).key(), label: a.label().into(), hint: a.hint().into() }).collect(),
        integration_verbs: IntegrationVerb::ALL.iter().map(|v| v.label().to_string()).collect(),
        integrations: vec![],
    }
}

// ---------------------------------------------------------------- input rules

pub fn normalize_username(s: &str) -> Result<String, String> {
    let u = s.trim().to_lowercase();
    let ok_len = (3..=32).contains(&u.chars().count());
    let ok_chars = u.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_'));
    if ok_len && ok_chars {
        Ok(u)
    } else {
        Err("A username is 3 to 32 characters: letters a to z, digits, dot, hyphen or underscore.".into())
    }
}

/// A username made from a name, for people who had none ("Avery Tech" becomes "avery").
pub fn username_from_name(name: &str, id: Id) -> String {
    let first: String = name.split_whitespace().next().unwrap_or("").to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect();
    let mut u: String = first.chars().take(28).collect();
    if u.len() < 3 {
        u = format!("{u}user{id}");
    }
    u
}

pub fn clean_person_name(s: &str) -> Result<String, String> {
    let n = s.trim().to_string();
    if n.is_empty() || n.chars().count() > 60 || n.chars().any(|c| c.is_control()) {
        return Err("A name is 1 to 60 characters.".into());
    }
    Ok(n)
}

pub fn validate_password(s: &str) -> Result<(), String> {
    if (8..=128).contains(&s.chars().count()) {
        Ok(())
    } else {
        Err("A password is 8 to 128 characters.".into())
    }
}

/// Permission keys from a screen, checked: an unknown key is refused, not dropped.
pub fn parse_permissions(keys: &[String]) -> Result<BTreeSet<Permission>, String> {
    keys.iter().map(|k| Permission::from_key(k).ok_or_else(|| format!("There is no permission called {k}."))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_permission_has_one_key_and_reads_back() {
        let all = Permission::all();
        let keys: BTreeSet<String> = all.iter().map(|p| p.key()).collect();
        assert_eq!(keys.len(), all.len());
        for p in &all {
            assert_eq!(Permission::from_key(&p.key()), Some(*p));
        }
        assert_eq!(Permission::from_key("tickets.delete"), None, "no command deletes tickets");
        assert_eq!(Permission::Do(Action::FinalizeInvoice).key(), "action.finalize_invoice");
        assert!(parse_permissions(&["tickets.view".into(), "nope".into()]).unwrap_err().contains("nope"));
    }

    #[test]
    fn starting_roles_hold_what_the_issue_says() {
        let r = starting_roles();
        let get = |id: Id| Access::of(r.iter().find(|x| x.0 == id).unwrap().2.clone());
        let (manager, tech, finance) = (get(2), get(3), get(4));
        use Action::*;
        use Area::*;
        use Permission::{Can, Do};
        use Verb::*;
        assert!(!manager.can(Do(ManageUsers)) && !manager.can(Do(ChangeSettings)));
        assert!(manager.can(Do(FinalizeInvoice)) && manager.can(Can(Users, View)) && manager.view(DashboardMoney));
        assert!(tech.can(Can(Tickets, Edit)) && tech.can(Can(Clients, Create)) && tech.can(Can(Time, Create)));
        for p in [Can(Invoices, View), Can(Payments, View), Can(Contracts, Edit), Can(DashboardMoney, View), Do(RecordPayment)] {
            assert!(!tech.can(p), "{p:?}");
        }
        assert!(finance.can(Do(IssueCreditNotes)) && manager.can(Do(IssueCreditNotes)) && !tech.can(Do(IssueCreditNotes)));
        assert!(finance.can(Can(Contracts, Delete)) && finance.can(Do(RecordPayment)) && finance.view(DashboardMoney) && finance.view(Time));
        assert!(!finance.view(Tickets) && !finance.can(Can(Clients, Edit)) && !finance.can(Can(Time, Create)));
        // #50: technicians add charges to tickets (and take a wrong one off), never invoice them;
        // finance does billing.
        assert!(tech.can(Can(Charges, Create)) && tech.can(Can(Charges, Delete)) && !tech.can(Can(Charges, Edit)));
        assert!(finance.can(Can(Charges, Edit)) && manager.can(Can(Charges, Delete)));
        assert!(Access::admin().can(Do(ManageUsers)));
        assert_eq!(Access::admin().keys().len(), Permission::all().len());
        // #36: managers and finance see reports; technicians do not.
        assert!(manager.can(Can(Reports, View)) && finance.can(Can(Reports, View)) && !tech.can(Can(Reports, View)));
        // #29: managers approve timesheets; technicians and finance do not.
        assert!(manager.can(Do(ApproveTimesheets)) && !tech.can(Do(ApproveTimesheets)) && !finance.can(Do(ApproveTimesheets)));
        // #78: managers edit templates, finance looks, technicians do not see them.
        assert!(manager.can(Can(Templates, View)) && manager.can(Can(Templates, Edit)));
        assert!(finance.can(Can(Templates, View)) && !finance.can(Can(Templates, Edit)) && !tech.can(Can(Templates, View)));
        // #25: the Patch panel for technicians and up, not finance.
        assert!(tech.view(Patch) && manager.view(Patch) && !finance.view(Patch));
        // #67: node billing for managers and finance, not technicians.
        assert!(manager.can(Can(Nodes, Edit)) && finance.can(Can(Nodes, Edit)) && !tech.view(Nodes));
        // #68: importing assets is for managers (and Admin) only.
        assert!(manager.can(Do(ImportAssets)) && !tech.can(Do(ImportAssets)) && !finance.can(Do(ImportAssets)));
        // #41: quotes for managers and finance, not technicians.
        assert!(manager.can(Can(Quotes, Delete)) && finance.can(Can(Quotes, Edit)) && !tech.view(Quotes));
        // #40: the schedule for managers (all) and technicians (no removing), not finance.
        assert!(manager.can(Can(Projects, Delete)) && tech.can(Can(Projects, Edit)) && !tech.can(Can(Projects, Create)) && finance.view(Projects) && !finance.can(Can(Projects, Edit)));
        assert!(manager.can(Can(Schedule, Delete)) && tech.can(Can(Schedule, Edit)) && !tech.can(Can(Schedule, Delete)) && !finance.view(Schedule));
    }

    #[test]
    fn the_grid_marks_verbs_no_command_uses() {
        let c = permission_catalog();
        let time = c.areas.iter().find(|a| a.key == "time").unwrap();
        assert_eq!(time.cells, vec![Some("time.view".into()), Some("time.create".into()), None, None]);
        assert_eq!(c.actions.len(), 15);
    }

    #[test]
    fn input_rules() {
        assert_eq!(normalize_username("  Avery ").unwrap(), "avery");
        assert!(normalize_username("ab").is_err() && normalize_username("a b c").is_err());
        assert_eq!(username_from_name("Avery Tech", 1), "avery");
        assert_eq!(username_from_name("Al", 7), "aluser7");
        assert_eq!(username_from_name("  ", 3), "user3");
        assert!(validate_password("short").is_err() && validate_password("long enough").is_ok());
        assert!(clean_person_name(" ").is_err());
        assert!(refusal(Permission::Can(Area::Invoices, Verb::View)).contains("Invoices: view"));
    }
}
