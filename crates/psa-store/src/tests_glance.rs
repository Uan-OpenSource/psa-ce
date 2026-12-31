//! Money at a glance (#58): every figure equals the list it opens.

use super::tests_charges::NOW;
use super::*;

#[test]
fn invoice_figures_equal_the_lists_they_open_for_everyone_and_each_client() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let mut clients: Vec<Option<Id>> = vec![None];
    clients.extend(d.list_clients("").unwrap().iter().map(|c| Some(c.id)));
    let mut seen = [0i64; 4];
    for c in clients {
        let g = d.invoice_glance(c, NOW).unwrap();
        for (k, set) in InvoiceSet::ALL.iter().enumerate() {
            let fig = match set {
                InvoiceSet::Draft => g.draft,
                InvoiceSet::Open => g.open,
                InvoiceSet::Overdue => g.overdue,
                InvoiceSet::Paid30 => g.paid_30,
            };
            let list = d.invoice_set(c, *set, NOW).unwrap();
            let sum: Cents = list.iter().map(|i| set.amount(i)).sum();
            assert_eq!((fig.count, fig.amount), (list.len() as i64, sum), "{set:?} for {c:?}");
            if c.is_none() {
                seen[k] = fig.count;
            }
        }
        if let Some(id) = c {
            let cg = d.client_glance(id, NOW).unwrap();
            let open: Cents = d.invoice_set(Some(id), InvoiceSet::Open, NOW).unwrap().iter().map(|i| i.owed()).sum();
            let fin = d.invoices(Some(id), Some(InvoiceState::Finalized)).unwrap();
            assert_eq!(cg.balance, open);
            assert_eq!(cg.balance, d.client_ageing(id, NOW).unwrap().total, "the balance is money owed by age");
            assert_eq!((cg.invoices, cg.invoiced), (fin.len() as i64, fin.iter().map(|i| i.total).sum::<Cents>()));
            let lapsed: Cents = d.credit_lots(id).unwrap().iter().filter(|l| l.is_due(&date_text(d.today(NOW).unwrap()))).map(|l| l.left).sum();
            assert_eq!(cg.credit, d.credit_ledger(id).unwrap().iter().map(|x| x.amount).sum::<Cents>() - lapsed, "credit whose date has passed is not counted (#83)");
            assert_eq!(cg.prepaid_minutes.is_some(), !d.prepaid_ledger(id).unwrap().is_empty());
        }
    }
    assert!(seen.iter().all(|n| *n > 0), "the sample has drafts, open, overdue and recently paid invoices: {seen:?}");
    // Overdue is the same set the reminders and the dashboard use (#57).
    assert_eq!(d.invoice_set(None, InvoiceSet::Overdue, NOW).unwrap().len(), d.overdue_invoices(None, NOW).unwrap().len());
}
