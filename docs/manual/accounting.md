# Accounting export

The **Accounting** screen makes export batches for your accounting software and holds the account
codes they use. The left side has two parts: **Export batches** and **Account codes**.

## Making a batch

1. Choose the range with **From** and **To** (typed dates) or a quick range such as **Last month**
   or **This year**.
2. **Only records not exported before** is ticked by default. It leaves out anything an earlier
   batch already took. Untick it to take everything in the range.
3. The preview says what the batch would take: invoices, credit notes and payments.
4. If some record has no account code yet, the preview says which, and shows an **Account codes**
   button. Set the codes first.
5. When the preview is ready, press **Make the batch**.

A batch keeps the codes it was made with, so changing a code later does not change it.

## History and files

Each batch is listed under **History** with its number, range, when and who made it, and what it
took. Its three file buttons save a file to the Exports folder of your documents folder
([where the files go](first-run.md#where-the-documents-go)):

- **CSV**: one row per invoice line, invoice tax, credit note and payment, each naming the account
  credited and the account debited.
- **Nummly customers** and **Nummly items**: the app's own text says these are the batch's
  customers, and its services and items with their income accounts, for import as lists. This
  manual does not confirm how that service imports them.

## Account codes

**Account codes** lists each kind of record with its code and when it was last set. Type a code
and press **Save codes**. Only the codes you changed are saved. A refusal stops the save and keeps
what you typed.

See also [what is missing](../rune.md#still-missing-on-accounting-reports-and-the-dashboard).
