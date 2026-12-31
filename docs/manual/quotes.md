# Quotes

The **Quotes** screen lists quotes, with **New quote** and a filter by client (**All clients**
or **Quotes of client**).

## A quote

A quote has a client, a contact, a title, the date it is **Valid until** (a blank date means so
many days from today, as set in [Settings > Invoice numbers](settings.md)), and **Quote notes**,
which are printed on the quote, such as delivery or terms.

Lines are added with **Add product**, **Add labour**, **Add service** (a monthly service) and
**Add other**. Each line has its kind, its item (from the catalogue, or typed), a description, a
quantity or hours, a price, a tax flag, and a **Remove** button. The totals show the one-off and
monthly amounts, the margin and the tax.

**Save quote** (or **Add quote** for a new one) keeps the draft. Nothing is sent to the client.

## Sending and answers

- **Email the quote** sends it, with its PDF, to the address in **Email to**, which starts with the
  quote's contact; type another or pick a contact. It numbers the quote and freezes this version.
  A sent quote can be sent again with **Email again**. The mail server is set in **Settings > Email**.
- **Mark sent** numbers and freezes it without emailing, for a quote handed over another way.
- **Accepted** and **Declined** record the client's answer. Type who answered and, if there is one, a
  note such as a PO number. An expired quote needs a new version before it can be accepted.
- **New version** makes a new version from a sent one.
- **Save PDF** saves the version as a PDF in the Quotes folder of your documents folder.
- **Throw away draft** (or **Throw away this draft version**) deletes a draft that was never sent.

## Making things from an accepted quote

An accepted quote lists its lines. Tick the lines to use (if none is ticked, every free one-off
line is used). Each line is used once.

- **Make project** makes a project. Choose its billing: **Fixed fee from the quote total (before
  tax)** or **Time and materials (estimates per task)**.
- **Make one-off invoice** makes a draft invoice for the lines.
- **Make contract** makes a contract. Give the date its services start (**Contract starts**).

Each thing made is listed with **Open** and **Undo**. Undo frees its lines again.
