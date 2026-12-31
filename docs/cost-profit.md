# Cost rate per tech and profit (#81)

**Cost rates.** Settings > Cost rates (permission **See costs** to look, **Set cost rates** to change: Manager and
Finance, and Admin who holds everything; **Technicians never see any cost rate**). Each person has an hourly cost
kept by date (`tech_cost_rates`, layout 67, append-only): a rate applies from its date to the next one, a date is
set once, and a change is a later date, so the history is never edited. Before a person's first rate their time
has no cost rate; it is counted, not guessed.

**Time has a cost and a price.** An entry's cost is its (billed, #84) minutes x the rate on the day it started
(billing time zone) / 60 in integer cents, half away from zero, per entry. Its price is the invoice line it was
billed on (a contract's hourly line, or a charge).

**Reports > Profit** (needs See costs and Money figures). The finalized invoice lines issued in the range (the lines
of Reports > Revenue, before tax):

- revenue = the line's amount;
- product cost = the unit cost kept with the line (#33) x quantity, plus the item cost of non-time charges on it;
- labour cost = the cost of the time billed on it;
- profit = revenue - product cost - labour cost; margin = profit / revenue in whole percent ("No revenue" at 0).

Tables: by client, by contract, by service, by project (the project of the ticket the time or charge is on), labour
by tech (time billed, cost, entries without a rate) and the list of lines. Every table's total equals its figure and
the list; "Time without a cost rate" counts entries billed with no rate on their day, which cost $0.00 until a rate
is set. Saved as PDF or CSV like every report.

The sample gives each person a rate from January 1 and Avery a raise on October 1. The upgrade test is built on a
real layout-66 file and checks that Manager and Finance, not Technician, hold the new permissions.
Commands: `cost_rates` (See costs), `set_cost_rate` (See costs + Set cost rates), report `profit`.
