# Templates (#78)

Every document and email the PSA makes is built from a **template** the company can edit in
Settings > Document templates. Each template starts as exactly what the fixed code printed before
templates existed (tests keep that true: golden PDF files and the old email functions), so nothing
changes until someone edits one. Figures, lines and totals are never templated, only words, look
and layout.

Code: `crates/psa-core/src/templates/` (engine, placeholder lists, defaults), `crates/psa-store/src/templates.rs`
(layout 60: `doc_templates`, `template_versions`), `crates/psa-pdf/src/{style,invoice,quote,credit,sample}.rs`
(the layouts), `crates/psa-server/src/doc_templates.rs` (commands).

## The templates

| Key | What | Sent or made by |
|---|---|---|
| `pdf.invoice` | Invoice PDF | Open PDF on an invoice; attached to invoice, recurring and reminder emails |
| `pdf.quote` | Quote PDF | Save PDF on a quote; attached when it is sent |
| `pdf.credit_note` | Credit note PDF (new in #78) | Open PDF on a credit note; attached when it is emailed |
| `mail.invoice` | Invoice email | Email invoice; a recurring plan that emails |
| `mail.quote` | Quote email | Sending a quote |
| `mail.credit_note` | Credit note email (new) | Email on a credit note |
| `mail.reminder` | Payment reminder | Send reminder; the server's payment reminders |
| `mail.reply` | Ticket reply | A public update emailed to the contact; an automation's canned reply |
| `mail.survey` | Satisfaction survey | Asked when a ticket is resolved |
| `mail.escalation` | SLA escalation | To a board's manager at 70, 90 and 110 percent |
| `mail.credit_expiry` | Credit expiry reminder | The server's reminder before a client's credit on account expires (#83) |
| `mail.ticket_watch` | Ticket watcher email | The server's digest to a ticket's watchers: one email per ticket per beat (#79) |
| `mail.custom.N` | The company's own emails | An automation's "Send email from a template" |

The test email in Settings > Email stays fixed: it tests the mail server, not a document.

## Placeholders

`{name}` in a template stands for a value. `{{` and `}}` print a brace.

- An **unknown** placeholder, or a `{` with no `}`, is an error when the template is saved (the
  screen shows it while typing and Save stays off). A placeholder of another template is unknown.
- A known placeholder **with no value** prints nothing, and the preview warns ("{due_date} has no
  value here and prints empty"). The ones that are empty by design (marked "may be empty") never warn.
- Preview: "Leave out" simulates a missing value.
- An invoice email's card payment line (`{pay_block}`) is put at the end if an edit left it out, so
  the link is never lost.
- The survey email must keep `{score_links}`.

### Email placeholders

| Template | Placeholders |
|---|---|
| Invoice email | `{company}` `{client}` `{contact}` (may be empty) `{greeting}` `{number}` `{total}` `{due_date}` `{pay_block}` (may be empty) |
| Quote email | `{company}` (us when none is set) `{contact}` `{greeting}` `{reference}` `{title}` `{valid_until}` `{sums}` (may be empty) |
| Credit note email | `{company}` `{client}` `{contact}` `{greeting}` `{number}` `{amount}` `{invoice_number}` `{reason}` `{date}` |
| Reminder | `{company}` `{client}` `{number}` `{balance}` `{due_date}` `{due_phrase}` |
| Ticket reply | `{company}` `{reference}` `{title}` `{message}` `{agent}` (may be empty) `{signature}` |
| Survey | `{company}` `{contact}` `{greeting}` `{reference}` `{title}` `{score_links}` |
| Escalation | `{reference}` `{title}` `{clock}` `{percent}` `{used_percent}` `{used_minutes}` `{target_minutes}` `{level}` |
| Credit expiry | `{company}` `{client}` `{contact}` `{greeting}` `{amount}` `{expires}` `{days_left}` `{reference}` |
| Ticket watcher | `{company}` `{tech}` `{reference}` `{title}` `{client}` `{count}` `{updates}` |
| Automation emails | `{company}` `{client}` `{contact}` `{greeting}` `{reference}` `{title}` `{status}` `{priority}` `{assignee}` (may be empty) `{number}` `{balance}` `{due_date}` `{days_late}` |

An automation email on a ticket rule has the ticket's values; on an invoice rule the invoice's. What
does not apply prints empty and the run log names it ("no value for {number}").

### PDF texts

A PDF template has: **layout** (Classic: company left, title right; Mirrored: title left, company
right; Centered: company and logo in the middle, the title under them), **table headings** (Shaded
or Plain), **logo** (shown or hidden; Small, Normal, Large) and these texts. Only some take
placeholders:

| Text | Placeholders |
|---|---|
| Footer, left (default `{company} · {number}`) | `{company}` `{number}` `{client}` (may be empty) |
| Footer, right (default `Page {page} of {pages}`) | `{page}` `{pages}` |
| Heading on following pages | `{company}` `{number}` |
| Tax line with a region (default `Tax ({region} {rate})`) | `{region}` `{rate}` |
| Invoice payment instructions (empty: Settings > Company's text) | `{company}` `{number}` `{total}` `{balance}` `{due_date}` |
| Quote "How to accept" text | `{company}` `{reference}` `{valid_until}` |
| Credit note closing text | `{company}` `{number}` `{amount}` `{invoice_number}` |

Every other text (titles and labels such as BILL TO, Invoice date, Balance due) is plain words.
A card payment link goes under the payment instructions whichever text is used.

## Credit notes

A credit note has a PDF for the first time: company and logo as on the invoice it credits, client,
number and date, the invoice credited, the reason, the amount, how much settled the invoice and how
much became credit on account. Open PDF saves it in `<documents>/Credit notes/`. Email sends it with
the PDF (kind "Credit note" in the send log). This is the PDF and email part of #83; credit expiry
stays there.

## Editing, preview, history

- **Live preview** with sample data: emails as text, PDFs as the real page, drawn by the same layout
  code as the PDF (the server makes SVG from the page's own text and lines). The company's logo is used.
- **Version history**: every save, reset, restore, creation and deletion adds a line (who, when, what
  changed). History is append-only (a trigger refuses changes). **Restore** makes an earlier version
  current as a new version. **Reset to default** is recorded too.
- A template change applies to every print and email from then on, also of old documents (wording
  only: an invoice's company details and figures are frozen when it is finalized).

## Permissions

New area **Templates** (view, edit). Manager: both. Finance: view. Technician: none. View covers the
list, one template, the preview and the history; edit covers save, reset, restore and the company's own
emails (new, rename, delete). Credit note PDF needs Invoices: view, emailing it Invoices: edit.
Every command is in `guard.rs` and in its classification test.

## Automations

Three actions (docs/automations.md):

- **Send email from a template**: to the ticket's contact (an invoice rule: the client's first contact
  with an address), queued in the send log as an Automation email (an invoice rule attaches the invoice).
- **Send a canned reply** (ticket rules): the canned text becomes a public update and is emailed through
  the Ticket reply template.
- **Add a charge**: a charge item and quantity (minutes for an hourly item, units for the rest; one hour
  or one unit when empty) on the ticket, or for an invoice rule on the client.

A template cannot be deleted while a rule sends it.

## Storage

Layout 60: `doc_templates` (current content of every edited template, and the company's own emails with
their names), `template_versions` (append-only history), `mail_log.credit_note_id` and the send log's
kinds `credit_note` and `automation`. Upgrade tested on a real layout 59 file (backup `…layout59-backup`).
