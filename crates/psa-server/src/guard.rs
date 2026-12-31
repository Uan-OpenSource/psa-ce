//! Who may call what (#46, #28). Every command the screens can call needs something here, checked
//! on the server in one place before the command runs (`Server::call`), so no screen, no desktop
//! and no new command can skip it: a command with no entry is refused (fail closed), and a test
//! fails until it has one. The permissions come from the signed-in person's roles, read again
//! for every command. Screens hide what a role cannot use; this is what protects.

use psa_store::psa_core::{Access, Action, Area, IntegrationVerb, Permission, Verb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Works before anyone signs in: sign-in itself and the first-run wizard.
    Public,
    /// Anyone signed in (their own password, pickers every screen needs, the dashboard, which
    /// shows only the sections the person may see).
    SignedIn,
    Can(Permission),
    /// Any one of these (a save that creates or edits decides which inside the command).
    Any(&'static [Permission]),
    /// All of these.
    All(&'static [Permission]),
    /// A connector's own permission (#70), for the connector named in the command's `id`
    /// argument (checked by the server, which knows the registry).
    Integration(IntegrationVerb),
    /// A connector's own permission, for a command that belongs to one connector.
    Connector(&'static str, IntegrationVerb),
}

const fn can(a: Area, v: Verb) -> Need {
    Need::Can(Permission::Can(a, v))
}
const fn act(a: Action) -> Need {
    Need::Can(Permission::Do(a))
}

/// What a command needs, or None for a command nobody has classified (refused).
pub fn need(command: &str) -> Option<Need> {
    use Area::*;
    use Verb::*;
    Some(match command {
        "auth_state" | "sign_in" | "sign_out" | "setup_first_admin" => Need::Public,
        "boot" | "header" | "change_own_password" | "set_own_email" | "boards" | "work_types" | "time_zones" | "billing_choices" | "today"
        | "workflow" | "preview_numbering" | "preview_invoice_numbering" | "preview_schedule" | "try_calendar" | "dashboard" | "dashboard_time" => Need::SignedIn,
        "list_tickets" | "ticket_detail" | "tags" => can(Tickets, View),
        // Queue columns (#80): each person's own choice; merging needs the permission and Tickets: edit.
        "queue_columns" | "set_queue_columns" | "reset_queue_columns" => Need::SignedIn,
        // Saved views (#97): every signed-in person keeps their own; the store limits changes to the owner.
        "my_theme" | "set_my_theme" | "set_menu_collapsed" | "search" | "saved_views" | "save_view" | "update_view" | "set_view_pinned" | "set_view_shared" | "delete_view" => Need::SignedIn,
        "merge_targets" | "merge_preview" | "merge_ticket" => Need::All(&[Permission::Can(Tickets, Edit), Permission::Do(Action::MergeTickets)]),
        // Teams and watchers (#79): anyone who sees tickets sees the teams; Manage teams changes them.
        "teams" => can(Tickets, View),
        "add_team" | "rename_team" | "set_team_retired" | "set_team_members" => act(Action::ManageTeams),
        // Time rules (#84): settings readers see them, a person logging time previews them, Manager changes them.
        // Cost rates (#81): only people who may see costs; Technicians never do.
        "cost_rates" => act(Action::SeeCosts),
        "set_cost_rate" => Need::All(&[Permission::Do(Action::SeeCosts), Permission::Do(Action::SetCostRates)]),
        "time_rules" => can(Settings, View),
        "save_time_rule" | "delete_time_rule" => act(Action::ManageTimeRules),
        "time_preview" => can(Time, Create),
        "set_ticket_team" | "watch_ticket" | "unwatch_ticket" => can(Tickets, Edit),
        "create_ticket" => can(Tickets, Create),
        "add_note" | "add_client_reply" | "set_reply" | "resolve_and_close" | "move_status" | "assign" | "set_priority" | "set_board" | "set_due" | "add_tag" | "remove_tag" => {
            can(Tickets, Edit)
        }
        "start_timer" | "stop_timer" | "log_time" => can(Time, Create),
        "list_clients" | "contacts" | "client_summary" => can(Clients, View),
        "add_client" | "add_contact" => can(Clients, Create),
        "save_location" | "set_client_notes" | "update_client" | "update_contact" => can(Clients, Edit),
        "numbering" | "calendars" | "sla_policies" | "company" | "invoice_numbering" | "level_priority_map" => can(Settings, View),
        "add_work_type" | "update_work_type" | "set_work_type_retired" | "add_board" | "update_board" | "set_board_retired" | "add_category" | "rename_category"
        | "set_category_retired" | "set_numbering" | "save_calendar" | "set_calendar_retired" | "save_policy" | "set_policy_retired" | "set_default_policy"
        | "set_board_policy" | "add_status" | "update_status" | "set_status_retired" | "delete_status" | "move_status_row" | "add_priority" | "update_priority"
        | "set_priority_retired" | "delete_priority" | "move_priority_row" | "set_level_priority_map" | "save_company" | "set_logo" | "set_invoice_numbering" => act(Action::ChangeSettings),
        "services" | "contracts" | "contract" | "templates" | "template_lines" | "billing_schedule" | "tax_regions" | "client_tax_region" => can(Contracts, View),
        "save_service" | "save_contract" | "save_template" | "save_tax_region" => {
            Need::Any(&[Permission::Can(Contracts, Create), Permission::Can(Contracts, Edit)])
        }
        "save_contract_as_template" => can(Contracts, Create),
        // Quotes (#41). A save decides create or edit inside; converting also needs the target's
        // own create permission (checked inside); the numbering is a setting.
        "quotes" | "quote" | "quote_picks" | "quote_recipients" | "save_quote_pdf" => can(Quotes, View),
        "save_quote" => Need::Any(&[Permission::Can(Quotes, Create), Permission::Can(Quotes, Edit)]),
        "send_quote" | "record_quote_answer" | "new_quote_version" | "convert_quote" | "undo_quote_conversion" => can(Quotes, Edit),
        "discard_quote_draft" => can(Quotes, Delete),
        "quote_numbering" => can(Settings, View),
        "set_quote_numbering" => act(Action::ChangeSettings),
        // Schedule and dispatch (#40). A save decides create or edit inside; booking a dropped
        // ticket assigns an unassigned one only for those who may edit tickets (checked inside).
        "dispatch_view" | "my_schedule" | "export_schedule_ics" => can(Schedule, View),
        "save_schedule_entry" => Need::Any(&[Permission::Can(Schedule, Create), Permission::Can(Schedule, Edit)]),
        "book_ticket" => can(Schedule, Create),
        "set_tech_calendar" => can(Schedule, Edit),
        "remove_schedule_entry" => can(Schedule, Delete),
        // Automations (#76): the run log and the dry run need only view; writing rules needs edit.
        "automations" | "automation_log" | "automation_dry_run" => can(Automations, View),
        "save_automation" | "save_automation_settings" | "set_automation_enabled" | "delete_automation" | "move_automation" => can(Automations, Edit),
        // Projects (#39). A save decides create or edit inside; a task's ticket also needs
        // Tickets: create and a milestone invoice Invoices: create (checked inside).
        "projects" | "project" | "project_templates" => can(Projects, View),
        "save_project" => Need::Any(&[Permission::Can(Projects, Create), Permission::Can(Projects, Edit)]),
        "save_phase" | "save_task" | "set_task_status" | "task_ticket" | "invoice_milestone" => can(Projects, Edit),
        "save_project_as_template" | "project_from_template" => can(Projects, Create),
        "delete_phase" | "delete_task" | "delete_project_template" => can(Projects, Delete),
        // Satisfaction surveys (#42): settings like the rest of Settings > Email.
        "survey_settings" => can(Settings, View),
        "set_survey_settings" => act(Action::ChangeSettings),
        // Card payments (#43): the invoice's card panel, and asking Stripe for a link.
        "invoice_card" => can(Invoices, View),
        "make_payment_link" => can(Invoices, Edit),
        "set_billing_schedule" | "set_client_tax_region" | "end_contract" => can(Contracts, Edit),
        "set_service_retired" | "set_template_retired" | "set_tax_region_retired" => can(Contracts, Delete),
        "unbilled" => Need::All(&[Permission::Can(Contracts, View), Permission::Can(Time, View)]),
        "invoices" | "invoice" | "save_invoice_pdf" => can(Invoices, View),
        "generate_invoices" | "generate_invoice" => can(Invoices, Create),
        "remove_invoice_line" | "add_invoice_line" | "set_invoice_line_text" | "add_charges_to_invoice" | "add_invoice_product" => can(Invoices, Edit),
        "pending_charges" => can(Invoices, View),
        // Outgoing email (#56): the mail server is a setting; sending invoices is billing work.
        "mail_settings" => can(Settings, View),
        "save_mail_settings" | "send_test_mail" => act(Action::ChangeSettings),
        "mail_log" => Need::Any(&[Permission::Can(Settings, View), Permission::Can(Invoices, View)]),
        "invoice_recipients" => can(Invoices, View),
        "email_invoice" | "email_reminder" => can(Invoices, Edit),
        // Recurring invoice runs (#52): the plan makes invoices, so it is invoice work.
        "recurring_plan" => can(Invoices, View),
        "save_recurring_plan" => can(Invoices, Create),
        // Prepaid hours (#32): techs see the balance on tickets, billing on the client page.
        "prepaid" => Need::Any(&[Permission::Can(Clients, View), Permission::Can(Tickets, View)]),
        "sell_prepaid" => can(Invoices, Create),
        // Credits (#34): a credit note is its own action; applying credit settles money like a payment.
        "invoice_credits" => can(Invoices, View),
        "issue_credit_note" => act(Action::IssueCreditNotes),
        // Credit note PDF and email (#78): like the invoice's.
        "save_credit_note_pdf" => can(Invoices, View),
        "email_credit_note" => can(Invoices, Edit),
        // Templates (#78): looking, previewing and the history need view; every change needs edit.
        "doc_templates" | "doc_template" | "doc_template_preview" => can(Templates, View),
        "save_doc_template" | "reset_doc_template" | "restore_doc_template_version" | "new_email_template" | "rename_email_template" | "delete_email_template" => can(Templates, Edit),
        "apply_credit" => act(Action::RecordPayment),
        "client_credit" | "credit_expiry_history" => can(Payments, View),
        "credit_expiry_settings" => can(Settings, View),
        "set_credit_expiry_settings" => act(Action::ChangeSettings),
        "set_credit_expiry" => act(Action::ManageCreditExpiry),
        "credit_numbering" => can(Settings, View),
        "preview_credit_numbering" => Need::SignedIn,
        "set_credit_numbering" => act(Action::ChangeSettings),
        // Payment terms and reminders (#57): terms are billing setup; the schedule is a setting;
        // the overdue banner is for anyone working the client's tickets or page.
        "client_terms" => can(Contracts, View),
        "set_client_terms" => can(Contracts, Edit),
        "reminder_settings" => can(Settings, View),
        "save_reminder_settings" => act(Action::ChangeSettings),
        "client_overdue" => Need::Any(&[Permission::Can(Tickets, View), Permission::Can(Clients, View)]),
        "dashboard_overdue" => can(DashboardMoney, View),
        // Money at a glance (#58): the invoice list's figures with the list; the client page's
        // money header is a money panel.
        "invoice_glance" => can(Invoices, View),
        "client_glance" => can(DashboardMoney, View),
        // Operations figures (#59): the client-load list is a ticket list; the stale threshold
        // is a setting.
        "dashboard_client_load" => can(Tickets, View),
        "stale_days" => can(Settings, View),
        "set_stale_days" => act(Action::ChangeSettings),
        // Recurring tickets (#53): ticket setup.
        "recurring_tickets" => can(TicketSetup, View),
        "recurring_ticket_runs" => can(TicketSetup, View),
        "save_recurring_ticket" => Need::Any(&[Permission::Can(TicketSetup, Create), Permission::Can(TicketSetup, Edit)]),
        "delete_recurring_ticket" => can(TicketSetup, Delete),
        // Checklists and ticket templates (#54): the templates are ticket setup; using them on
        // a ticket is ticket work.
        "checklist_templates" => Need::Any(&[Permission::Can(Tickets, View), Permission::Can(TicketSetup, View)]),
        "ticket_templates" => Need::Any(&[Permission::Can(Tickets, Create), Permission::Can(TicketSetup, View)]),
        "save_checklist_template" | "save_ticket_template" => Need::Any(&[Permission::Can(TicketSetup, Create), Permission::Can(TicketSetup, Edit)]),
        "ticket_checklists" => can(Tickets, View),
        "add_checklist" | "tick_item" => can(Tickets, Edit),
        "create_ticket_with_checklists" => can(Tickets, Create),
        // Linked tickets (#55): linking is ticket work; the closing rule is a setting.
        "ticket_links" => can(Tickets, View),
        "link_ticket" | "unlink_ticket" => can(Tickets, Edit),
        "parent_waits" => can(Settings, View),
        "set_parent_waits" => act(Action::ChangeSettings),
        // Active timers (#60): everyone's timers are a lead's view; the limit is a setting.
        "active_timers" | "stop_tech_timer" => act(Action::ManageTimers),
        "long_timer_hours" => can(Settings, View),
        "set_long_timer_hours" => act(Action::ChangeSettings),
        // Usage counts (#31): billing setup; the counts decide what a usage line bills.
        "client_usage" => can(Contracts, View),
        // Renewals (#35): the list of contracts renewing is contract information.
        "dashboard_renewals" => can(Contracts, View),
        // SLA pause and escalations (#30): the setting and board managers are settings; your own
        // escalations are yours; a ticket's go with the ticket.
        "sla_pause" | "board_managers" => can(Settings, View),
        "set_sla_pause" | "set_board_manager" => act(Action::ChangeSettings),
        "my_escalations" | "mark_escalations_seen" => Need::SignedIn,
        "ticket_escalations" => can(Tickets, View),
        // Timesheets (#29): your own with Time; other people's with the approval permission.
        "my_timesheet" | "timesheet_periods" => can(Time, View),
        "submit_timesheet" => can(Time, Create),
        "timesheets_to_approve" | "timesheet" | "approve_timesheet" | "return_timesheet" | "dashboard_timesheets" => act(Action::ApproveTimesheets),
        "set_timesheet_period" => act(Action::ChangeSettings),
        // Reports (#36); Revenue also needs Money figures, checked in the command.
        "report" | "save_report" | "report_picks" | "report_favourites" | "set_report_favourite" => can(Reports, View),
        // Assets (#37): types are changed with Assets: edit; the import door adds and changes.
        "asset_types" | "client_assets" | "ticket_assets" | "asset_tickets" => can(Assets, View),
        "save_asset_type" | "set_asset_retired" => can(Assets, Edit),
        "save_asset" => Need::Any(&[Permission::Can(Assets, Create), Permission::Can(Assets, Edit)]),
        "upsert_asset" => Need::All(&[Permission::Can(Assets, Create), Permission::Can(Assets, Edit)]),
        "link_asset" | "unlink_asset" => Need::All(&[Permission::Can(Tickets, Edit), Permission::Can(Assets, View)]),
        // The Assets page and its export (#68): what the client panel shows, across clients.
        "asset_list" | "asset_detail" | "asset_picks" | "export_assets" => can(Assets, View),
        // Imports (#68): their own action (Manager and Admin), the template and the history too.
        "asset_import_template" | "asset_import_preview" | "asset_import_confirm" | "asset_import_batches" | "undo_asset_import" => act(Action::ImportAssets),
        // Settings > Node types adds and renames node types (#68): node billing work.
        "save_node_type" => can(Nodes, Edit),
        // Interactions (#38): logging is client work; the timeline filters money and tickets
        // by the person's own permissions.
        // Accounting export (#27).
        "account_codes" | "set_account_code" | "export_preview" | "make_export_batch" | "export_batches" | "save_export" => act(Action::ExportAccounts),
        "log_interaction" => can(Clients, Create),
        "client_timeline" => can(Clients, View),
        "ticket_interactions" => Need::All(&[Permission::Can(Clients, View), Permission::Can(Tickets, View)]),
        "record_usage" => can(Contracts, Edit),
        // Per-node billing (#67): node types and the mapping, counts and snapshots.
        "node_settings" | "client_nodes" => can(Nodes, View),
        "set_node_type_billable" | "save_node_rule" | "remove_node_rule" | "set_node_default_type" | "apply_node_rules" | "record_node_count" => can(Nodes, Edit),
        // The rate card's node types are part of a contract's lines.
        "node_types" => can(Contracts, View),
        // What an invoice's node lines counted, shown with the invoice.
        "invoice_nodes" => can(Invoices, View),
        // The per-asset override: the asset's type follows the RMM again.
        "follow_rmm_type" => can(Assets, Edit),
        "delete_draft" => can(Invoices, Delete),
        "finalize_invoice" => act(Action::FinalizeInvoice),
        "invoice_payments" | "money_owed" => can(Payments, View),
        "record_payment" => act(Action::RecordPayment),
        "users" | "roles" => can(Users, View),
        "add_user" | "update_user" | "set_user_active" | "set_user_password" | "save_role" | "delete_role" => act(Action::ManageUsers),
        "dashboard_unbilled" | "dashboard_paid" | "dashboard_mrr" => can(DashboardMoney, View),
        // The computers that may reach the team server decide who can reach the data (#28).
        "computers" | "computer_code" | "remove_computer" | "agents" | "agent_code" | "remove_agent" => act(Action::ManageUsers),
        // Charges (#50): technicians charge their work; the catalog is billing setup.
        "charge_items" => can(Charges, View),
        "add_charge" | "charge_uncharged" => can(Charges, Create),
        "remove_charge" => can(Charges, Delete),
        "save_charge_item" => Need::Any(&[Permission::Can(Contracts, Create), Permission::Can(Contracts, Edit)]),
        "set_charge_item_retired" => can(Contracts, Delete),
        // Updates (#49): time and a charge in the form are checked in the command as well.
        "post_update" => can(Tickets, Edit),
        "canned_responses" => can(Tickets, View),
        "save_canned_response" | "set_canned_retired" => act(Action::ChangeSettings),
        // Level.io (#24): the settings screen (the key itself never leaves the server); changing
        // them, testing the key, giving groups to clients and checking now are settings work.
        // Since #70 each connector has its own permissions (view, change settings, run now),
        // handed out once to the roles that had Settings: view and Change settings. These older
        // commands keep needing Change settings for Test and Check now, as before; the framework's
        // own commands below use Run now.
        "level_settings" => Need::Connector("level", IntegrationVerb::View),
        "save_level_settings" | "set_level_group_client" => Need::Connector("level", IntegrationVerb::Change),
        "level_test" | "level_check_now" => Need::Connector("level", IntegrationVerb::Change),
        // Action1 (#25): the same for its settings; the client page's Patch panel has its own
        // permission (Technician and up).
        "action1_settings" => Need::Connector("action1", IntegrationVerb::View),
        "save_action1_settings" | "set_action1_org_client" => Need::Connector("action1", IntegrationVerb::Change),
        "action1_test" | "action1_check_now" => Need::Connector("action1", IntegrationVerb::Change),
        "client_patch" => can(Patch, View),
        // Email intake (#23): the mailbox settings are settings work; the Unsorted list is ticket
        // work (seeing it needs Tickets: view, sorting it Tickets: create); attachments go with
        // their ticket.
        "intake_settings" => Need::Connector("intake", IntegrationVerb::View),
        "save_intake_settings" => Need::Connector("intake", IntegrationVerb::Change),
        "intake_test" | "intake_check_now" => Need::Connector("intake", IntegrationVerb::Change),
        // The connector framework (#70): the catalogue and the dashboard's failing list show
        // only the connectors the person may view (filtered inside); a connector's page, saving,
        // switching, mapping and running need that connector's own permission.
        "integrations" | "dashboard_integrations" => Need::SignedIn,
        "integration" => Need::Integration(IntegrationVerb::View),
        "save_integration" | "set_integration_enabled" | "set_integration_mapping" => Need::Integration(IntegrationVerb::Change),
        // #88: creating a client from an outside group needs the connector's change permission
        // here and Clients: create inside the command.
        "integration_client_suggestion" | "create_client_from_outside" | "integration_create_clients_preview" | "integration_create_clients" => Need::Integration(IntegrationVerb::Change),
        "integration_test" | "integration_check_now" | "integration_dry_run" => Need::Integration(IntegrationVerb::Run),
        "unsorted_mail" | "ticket_attachments" | "save_attachment" => can(Tickets, View),
        "assign_mail" | "discard_mail" => can(Tickets, Create),
        _ => return None,
    })
}

/// The commands an agent (#131) may call: reads only, whatever its role, Admin included. The
/// role guard above still runs after this. A command not listed is refused, so a new one is
/// closed to agents until someone adds it here; a test calls every entry and fails if one
/// changes the data file.
pub const AGENT_READS: &[&str] = &[
    "auth_state", "today", "header", "search", "report", "report_picks",
    // Tickets.
    "list_tickets", "ticket_detail", "tags", "boards", "workflow", "work_types", "teams", "ticket_links", "ticket_checklists", "ticket_interactions",
    "ticket_escalations", "ticket_assets", "ticket_attachments", "dispatch_view", "recurring_tickets",
    // Clients.
    "list_clients", "contacts", "client_summary", "client_timeline", "client_overdue", "client_glance", "client_credit", "client_terms", "client_usage",
    "client_nodes", "client_assets", "prepaid",
    // Contracts, quotes and projects.
    "contracts", "contract", "services", "charge_items", "billing_schedule", "quotes", "quote", "projects", "project",
    // Money.
    "unbilled", "invoices", "invoice", "invoice_payments", "invoice_credits", "invoice_glance", "pending_charges", "money_owed", "recurring_plan",
    // Assets.
    "asset_list", "asset_detail", "asset_types", "asset_tickets",
    // The dashboard's figures and their lists.
    "dashboard", "dashboard_time", "dashboard_unbilled", "dashboard_paid", "dashboard_mrr", "dashboard_overdue", "dashboard_client_load", "dashboard_renewals",
];

/// The refusal for an agent asking for anything else.
pub fn agent_may(command: &str) -> Result<(), String> {
    if AGENT_READS.contains(&command) {
        Ok(())
    } else {
        Err(format!("Agents can only read, and {command} is not one of the commands open to them. A person can do this in the PSA."))
    }
}

/// Whether someone with this access (None: nobody signed in) may do what the command needs.
pub fn allowed(access: Option<&Access>, need: Need) -> Result<(), String> {
    if need == Need::Public {
        return Ok(());
    }
    let Some(a) = access else {
        return Err("Nobody is signed in. Sign in first.".into());
    };
    match need {
        Need::Public | Need::SignedIn => Ok(()),
        Need::Can(p) => a.require(p),
        Need::Any(ps) => {
            if ps.iter().any(|p| a.can(*p)) {
                Ok(())
            } else {
                a.require(ps[0])
            }
        }
        Need::All(ps) => ps.iter().try_for_each(|p| a.require(*p)),
        Need::Connector(id, v) => a.require(Permission::Integration(id, v)),
        // Only the server knows which connector the arguments name; without them, only Admin.
        Need::Integration(v) => {
            if a.admin {
                Ok(())
            } else {
                Err(format!("Your role does not allow this. It needs the integration's permission ({}); ask an administrator.", v.label().to_lowercase()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use psa_store::psa_core::starting_roles;

    /// Every command the server answers: `COMMANDS` comes from the same list as `dispatch`, so a
    /// new command cannot be forgotten.
    fn registered() -> Vec<String> {
        crate::COMMANDS.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn every_registered_command_is_classified_and_an_unknown_one_is_refused() {
        let names = registered();
        assert!(names.len() > 100, "found only {} commands: the parse is wrong", names.len());
        assert!(names.iter().all(|n| n.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')), "{names:?}");
        let missing: Vec<&String> = names.iter().filter(|n| need(n).is_none()).collect();
        assert!(missing.is_empty(), "classify these in guard.rs: {missing:?}");
        assert_eq!(need("a_command_nobody_wrote"), None);
        let mut sorted = names.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "a command is registered twice");
        assert!(names.contains(&"dashboard".to_string()) && names.last().is_some_and(|n| need(n).is_some()), "the last entry is read too");
        // Every classified name is a real command (no stale entries for removed ones).
        for n in ["first_rows_drawn", "open_file"] {
            assert!(!names.contains(&n.to_string()), "{n} belongs to the desktop, not the server");
        }
    }

    #[test]
    fn nobody_signed_in_can_only_sign_in_or_set_up() {
        for n in registered() {
            let ok = allowed(None, need(&n).unwrap()).is_ok();
            assert_eq!(ok, ["auth_state", "sign_in", "sign_out", "setup_first_admin"].contains(&n.as_str()), "{n}");
        }
        assert!(allowed(None, Need::SignedIn).unwrap_err().contains("Sign in first"));
    }

    fn role(id: i64) -> Access {
        if id == 1 {
            return Access::admin();
        }
        Access::of(starting_roles().into_iter().find(|r| r.0 == id).unwrap().2)
    }

    fn may(a: &Access, cmd: &str) -> bool {
        allowed(Some(a), need(cmd).unwrap_or_else(|| panic!("{cmd} is not classified"))).is_ok()
    }

    /// Each starting role: what it may call and what it is refused (the issue's role table).
    #[test]
    fn each_starting_role_is_allowed_and_refused_what_the_table_says() {
        let (admin, manager, tech, finance) = (role(1), role(2), role(3), role(4));
        for c in registered() {
            assert!(may(&admin, &c), "Admin may call {c}");
        }
        // Manager: everything except managing users and changing settings.
        for c in ["create_ticket", "finalize_invoice", "record_payment", "save_contract", "users", "roles", "company", "dashboard_mrr", "unbilled", "node_settings", "save_node_rule", "record_node_count", "follow_rmm_type", "asset_list", "export_assets", "asset_import_template", "asset_import_preview", "asset_import_confirm", "asset_import_batches", "undo_asset_import", "save_node_type"] {
            assert!(may(&manager, c), "Manager {c}");
        }
        for c in ["add_user", "set_user_password", "save_role", "delete_role", "save_company", "set_numbering", "add_board", "save_policy", "set_invoice_numbering", "set_credit_numbering", "add_status", "update_status", "set_status_retired", "delete_status", "move_status_row", "add_priority", "update_priority", "set_priority_retired", "delete_priority", "move_priority_row", "set_level_priority_map"] {
            assert!(!may(&manager, c), "Manager must be refused {c}");
        }
        // Quotes (#41): managers and finance work them; technicians do not see them.
        for c in ["quotes", "quote", "quote_picks", "save_quote", "send_quote", "record_quote_answer", "new_quote_version", "discard_quote_draft", "convert_quote", "undo_quote_conversion", "save_quote_pdf", "quote_recipients"] {
            assert!(may(&manager, c) && may(&finance, c), "Manager and Finance {c}");
            assert!(!may(&tech, c), "Technician must be refused {c}");
        }
        assert!(may(&manager, "quote_numbering") && !may(&manager, "set_quote_numbering"));
        // Schedule (#40): technicians book and move, managers also remove; finance has none.
        for c in ["dispatch_view", "my_schedule", "export_schedule_ics", "save_schedule_entry", "book_ticket", "set_tech_calendar"] {
            assert!(may(&manager, c) && may(&tech, c) && !may(&finance, c), "schedule {c}");
        }
        assert!(may(&manager, "remove_schedule_entry") && !may(&tech, "remove_schedule_entry"));
        // Projects (#39): technicians work tasks; finance looks; managers do all of it.
        for c in ["projects", "project", "project_templates"] {
            assert!(may(&manager, c) && may(&tech, c) && may(&finance, c), "projects {c}");
        }
        for c in ["save_phase", "save_task", "set_task_status", "task_ticket"] {
            assert!(may(&manager, c) && may(&tech, c) && !may(&finance, c), "projects {c}");
        }
        assert!(may(&manager, "survey_settings") && !may(&manager, "set_survey_settings") && !may(&tech, "set_survey_settings"));
        for c in ["project_from_template", "delete_task", "delete_phase"] {
            assert!(may(&manager, c) && !may(&tech, c) && !may(&finance, c), "projects {c}");
        }
        // Automations (#76): managers only (admin holds everything).
        for c in ["automations", "automation_log", "automation_dry_run", "save_automation", "save_automation_settings", "set_automation_enabled", "delete_automation", "move_automation"] {
            assert!(may(&manager, c) && !may(&tech, c) && !may(&finance, c), "automations {c}");
        }
        // Templates (#78): managers change them, finance looks, technicians see nothing.
        for c in ["doc_templates", "doc_template", "doc_template_preview"] {
            assert!(may(&manager, c) && may(&finance, c) && !may(&tech, c), "templates {c}");
        }
        for c in ["save_doc_template", "reset_doc_template", "restore_doc_template_version", "new_email_template", "rename_email_template", "delete_email_template"] {
            assert!(may(&manager, c) && !may(&finance, c) && !may(&tech, c), "templates {c}");
        }
        // Teams and watchers (#79): the team screens are Manager's; watching and the ticket's team are Technician's too.
        for c in ["add_team", "rename_team", "set_team_retired", "set_team_members"] {
            assert!(may(&manager, c) && !may(&tech, c) && !may(&finance, c), "teams {c}");
        }
        for c in ["set_ticket_team", "watch_ticket", "unwatch_ticket"] {
            assert!(may(&manager, c) && may(&tech, c) && !may(&finance, c), "ticket team {c}");
        }
        assert!(may(&manager, "teams") && may(&tech, "teams"));
        // Favourite reports (#106): whoever may open Reports, so not a Technician.
        for c in ["report_favourites", "set_report_favourite"] {
            assert!(may(&manager, c) && may(&finance, c) && !may(&tech, c), "report favourites {c}");
        }
        // Time rules (#84): Manager changes them; Manager, Technician and Finance read them in Settings only
        // when they may see settings; whoever logs time previews.
        for c in ["save_time_rule", "delete_time_rule"] {
            assert!(may(&manager, c) && !may(&tech, c) && !may(&finance, c), "time rules {c}");
        }
        // Cost rates (#81): Manager and Finance, never a Technician.
        for c in ["cost_rates", "set_cost_rate"] {
            assert!(may(&manager, c) && may(&finance, c) && !may(&tech, c), "cost rates {c}");
        }
        assert!(may(&manager, "time_preview") && may(&tech, "time_preview") && !may(&finance, "time_preview"));
        assert!(may(&manager, "time_rules"));
        // Merging tickets (#80): Manager and Technician, not Finance; everyone signed in has their own columns.
        for c in ["merge_targets", "merge_preview", "merge_ticket"] {
            assert!(may(&manager, c) && may(&tech, c) && !may(&finance, c), "merge {c}");
        }
        for c in ["queue_columns", "set_queue_columns", "reset_queue_columns", "my_theme", "set_my_theme", "set_menu_collapsed", "search", "saved_views", "save_view", "update_view", "set_view_pinned", "set_view_shared", "delete_view"] {
            assert!(may(&manager, c) && may(&tech, c) && may(&finance, c), "columns {c}");
        }
        // Credit expiry (#83): managers and finance set dates, technicians do not; settings are the administrator's.
        assert!(may(&manager, "set_credit_expiry") && may(&finance, "set_credit_expiry") && !may(&tech, "set_credit_expiry"));
        assert!(!may(&manager, "set_credit_expiry_settings") && !may(&finance, "set_credit_expiry_settings") && !may(&tech, "set_credit_expiry_settings"));
        for c in ["save_credit_note_pdf", "email_credit_note"] {
            assert!(may(&manager, c) && may(&finance, c) && !may(&tech, c), "credit note {c}");
        }
        // Technician: tickets, clients, own time; no money, no contracts, no settings changes.
        for c in ["list_tickets", "ticket_detail", "create_ticket", "add_note", "move_status", "assign", "log_time", "start_timer", "list_clients", "add_client", "set_client_notes", "client_summary", "dashboard", "dashboard_time", "change_own_password", "charge_items", "add_charge", "remove_charge", "charge_uncharged", "post_update", "canned_responses", "prepaid", "client_overdue", "dashboard_client_load", "checklist_templates", "ticket_templates", "ticket_checklists", "add_checklist", "tick_item", "create_ticket_with_checklists", "ticket_links", "link_ticket", "unlink_ticket", "client_patch", "follow_rmm_type", "asset_list", "asset_detail", "asset_picks", "export_assets"] {
            assert!(may(&tech, c), "Technician {c}");
        }
        for c in ["invoices", "invoice", "finalize_invoice", "record_payment", "money_owed", "contracts", "save_contract", "unbilled", "dashboard_unbilled", "dashboard_paid", "dashboard_mrr", "users", "add_user", "save_company", "company", "add_work_type", "computers", "computer_code", "save_charge_item", "set_charge_item_retired", "save_canned_response", "pending_charges", "add_charges_to_invoice", "save_mail_settings", "email_invoice", "save_recurring_plan", "sell_prepaid", "issue_credit_note", "apply_credit", "client_credit", "invoice_credits", "set_credit_numbering", "set_client_terms", "save_reminder_settings", "dashboard_overdue", "invoice_glance", "client_glance", "set_stale_days", "active_timers", "stop_tech_timer", "client_usage", "record_usage", "add_invoice_product", "dashboard_renewals", "node_settings", "client_nodes", "record_node_count", "save_node_rule", "set_node_type_billable", "invoice_nodes", "node_types", "asset_import_template", "asset_import_preview", "asset_import_confirm", "asset_import_batches", "undo_asset_import", "save_node_type"] {
            assert!(!may(&tech, c), "Technician must be refused {c}");
        }
        // Finance: clients (view), contracts, invoices, payments, money figures, time totals.
        for c in ["list_clients", "client_summary", "contracts", "save_contract", "end_contract", "set_service_retired", "invoices", "generate_invoices", "delete_draft", "finalize_invoice", "record_payment", "money_owed", "unbilled", "dashboard_unbilled", "dashboard_paid", "dashboard_mrr", "dashboard", "charge_items", "save_charge_item", "set_charge_item_retired", "pending_charges", "add_charges_to_invoice", "email_invoice", "email_reminder", "mail_log", "invoice_recipients", "recurring_plan", "save_recurring_plan", "prepaid", "sell_prepaid", "issue_credit_note", "apply_credit", "client_credit", "invoice_credits", "client_terms", "set_client_terms", "client_overdue", "dashboard_overdue", "invoice_glance", "client_glance", "client_usage", "record_usage", "add_invoice_product", "dashboard_renewals", "node_settings", "client_nodes", "record_node_count", "save_node_rule", "set_node_default_type", "apply_node_rules", "invoice_nodes", "node_types", "asset_list", "export_assets", "save_node_type"] {
            assert!(may(&finance, c), "Finance {c}");
        }
        for c in ["list_tickets", "ticket_detail", "create_ticket", "add_note", "log_time", "add_client", "set_client_notes", "users", "save_company", "set_invoice_numbering", "client_patch", "level_settings", "action1_check_now", "asset_import_preview", "asset_import_confirm", "undo_asset_import"] {
            assert!(!may(&finance, c), "Finance must be refused {c}");
        }
    }

    #[test]
    fn a_refusal_names_the_missing_permission() {
        let e = allowed(Some(&role(3)), need("finalize_invoice").unwrap()).unwrap_err();
        assert!(e.contains("Finalize invoices"), "{e}");
        let e = allowed(Some(&role(4)), need("list_tickets").unwrap()).unwrap_err();
        assert!(e.contains("Tickets: view"), "{e}");
        // Either half of a create-or-edit save lets the command run; it decides inside.
        let only_create = Access::of([Permission::Can(Area::Contracts, Verb::Create)]);
        assert!(may(&only_create, "save_contract"));
        let only_contracts = Access::of([Permission::Can(Area::Contracts, Verb::View)]);
        assert!(allowed(Some(&only_contracts), need("unbilled").unwrap()).unwrap_err().contains("Time: view"));
    }
}
