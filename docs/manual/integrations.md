# Integrations

Integrations are the connections from the PSA server to outside services. Each one is a
connector. The desktop app never talks to the services; the server does. Their keys and passwords
stay on the server, and no screen shows a secret again.

**Most outside services are untested with real accounts.** Level has been tested with a real account.
Email, Action1 and Stripe have only been tried against local stand-ins. Do not rely on those yet.

## All integrations

**Settings > All integrations** has a card for each connector you may see. A card shows its
state and its last success. The filters are **All**, **Connected**, **Failing** and **Available**.
You can search by **Search integrations** or pick a category.

On a card:

- **Set up** (or **Settings**) opens the connector's page.
- **Test** runs a test of the connection.
- **Check now** runs the connector's check at once.

A failing connector also shows on the [Dashboard](dashboard.md), with a button to its page.

## A connector's page

The connectors the server lists are **Level**, **Action1**, **Email intake** and **Stripe**.
Each page has:

- Its status and a **Switched on** switch.
- Its fields. A secret is never shown again. Its box says "Set: kept on the server (type to
  replace)" or "Not set", and typing a new value replaces it.
- **Save** (labelled **Save … settings**), **Test connection**, **Check now** and, for a connector
  that has one, **Dry run**. Test connection checks the connection without changing anything. A dry
  run reads the service and says what a check would do, also without changing anything.
- The service's groups, and the clients they go to. **Map to** a client that already exists,
  **Create client** for a new one, or **Create clients for all unmapped** for all of them. A
  choice saves at once.
- A **Run log**, kept for 90 days, with when each run was made, by whom and its outcome.

The connection section says what the server signs in with. A role that cannot change a connector
sees its page as read only, and is told so.

## Not in the app yet

The menu entries have no hint under them. Searching the catalogue and typing a new client's name
ask at each letter. A test or check holds up the app's other questions until the service answers,
as an email test does. See [what is missing](../rune.md#still-missing-on-settings).
