# Settings

**Settings** is the last item in the side menu. Its own menu on the left groups the pages under
five headings: Company, People, Tickets, Billing and Integrations. **Search settings** finds a page
by its name or by words on it, such as a field's name.

You see only the pages your roles allow. A page you may look at but not change says so: "Your
role can look at this but not change it."

Most pages have their own **Save** button. **Ctrl+S** saves **Our company** and a connector's page.
If you leave a page with something typed or chosen and not saved, PSA asks first: **Keep
editing** or **Leave without saving**.

## The pages

**Company**

- **Our company**: the name, address, phone, email and tax number on your invoices, the payment
  instructions, the payment terms and the logo. See [first run](first-run.md).
- **Dashboard**: when a ticket counts as stale, whether a parent ticket waits for its children,
  and when a running timer is flagged as long.
- **Documents**: the folder where this computer saves the files PSA makes. **Choose folder...**
  picks one, and **Use the default folder** goes back to it.
- **Asset types**: each kind of asset and its own fields. Types and fields are retired, not
  deleted, so an asset keeps its values.
- **Email**: the mail server, the sender, and the send log. **Save email settings** saves it and
  **Send a test email** sends a test. Email has not been tried with a real mail account.
- **Team server**: how this computer works, sharing, the computers that may join, and the agents
  that may read the data. See [working as a team](team.md) and [the command line](command-line.md).

**People**

- **My account**: the theme, your own email and your password (**Change password**).
- **Users**: who can sign in, their roles, their passwords, and deactivating them. Changing them
  needs the permission to manage users and roles. The list sorts, and has **Columns** and **Views**
  [as the client list does](clients.md#sorting-columns-and-saved-views).
- **Roles**: what each role may do, by area: view, create, edit and delete, and named actions.
  The Admin role can be neither edited nor deleted.
- **Teams**: groups of people a ticket can be assigned to.

**Tickets**

- **Boards**, with each board's categories, its manager and its SLA policy.
- **Statuses** and **Priorities**: the company's own lists, for every board or one.
- **Ticket numbers**: the prefix and the minimum digits of references.
- **Business hours**: calendars with working hours, a time zone, holidays, and a way to try a
  calendar before saving it.
- **SLA policies**: response and resolution targets per priority, counted in a calendar, and the
  statuses the clock pauses in.
- **Work types**: the kinds of time, and whether each bills by default.
- **Canned responses**: saved texts for a ticket update.
- **Checklists and templates**: checklists of steps, and ticket templates that fill in New ticket.
- **Time rules**: a minimum time, rounding and a required note, per work type or charge item.
- **Automations**: rules that the server runs when a condition is met, with a dry run and a log.
- **Satisfaction surveys**: on or off, how often a contact may be asked, and the score that opens
  a follow-up.

**Billing**

- **Cost rates**: what each person costs an hour, from a date. A rate is not edited; a change is
  a later date.
- **Services**: what you sell, how it is charged and its default rate.
- **Charge items**: labour by the hour and fixed charges.
- **Templates**: standard contract plans that new contracts start from.
- **Document templates**: the wording and layout of the invoice, quote and credit note PDFs and
  of each email. The preview uses sample data and changes no figure.
- **Tax rates**: one rate per region.
- **Invoice numbers**: the prefix, the next number and the validity days for quotes.
- **Payment reminders**: the days late a reminder goes out on.
- **Credits**: how long credit on account lasts, and when the client is reminded.
- **Node types**: which asset types bill per node, and how a device kind from an RMM maps to one.

**Integrations**

- **All integrations** lists each connector you may see, with its state. See [integrations](integrations.md).
- Each connector has its own page.

## Not in the app yet

The menu entries have no hint under them. Searching integrations and typing a new client's name
in a connector's form ask at each letter. Pages other than Team server do not read again when
someone else changes something: open the page again. The full list is in
[what is missing on Settings](../rune.md#still-missing-on-settings).
