# Contracts

The **Contracts** screen lists contracts, with **New contract** and a filter by client (**All
clients** or **Contracts of client**).

## A contract

A contract has a client, a name, a start date, and an end date or **No end date**. Its renewal is
one of **Ends on its end date**, **Renews automatically** or **Evergreen (reviewed yearly)**. For a
renewing contract, the form also takes the **Renewal term months** and **Notice days**.

Its lines are what it bills:

- **Add product** adds a product line: the product, its description on the invoice, the quantity,
  the price and the unit cost.
- **Add line** adds a service line: the service, its description on the invoice, its work type,
  and its rate and quantity. A service may be charged **Per node type**, **Counted monthly**
  or as a **Monthly fee**. A line for a per-unit service can count only the nodes that checked
  in with the RMM since the month before (**Checked in only**). Services are set up in
  [Settings > Services](settings.md).

**Save contract** (or **Add contract** for a new one) saves it, and **Cancel** leaves the form.
A new contract can **Start from template**, which copies a saved template's lines.
**Save as template** saves the lines as a template under the **New template name** you type.

## An existing contract

The contract page shows its terms and lines, with **Edit** to change them. **End contract**
ends it. It asks for the **Last day billed** or the date to **End on**.

Below the terms, **Unbilled time for** the contract lists the time not yet billed, with the date,
ticket, work type, hours, who it bills to and the amount. The list shows the first hundred
entries; the totals count them all.

## Unsaved changes

If you leave a contract you have changed and not saved, PSA asks first: **Keep editing** or
**Leave without saving**.
