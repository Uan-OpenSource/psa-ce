# Working as a team

Alone, the app keeps the data on your computer and opens no network port. For a team, the data
stays on one computer and the others join it. Every request is checked there against the
person's roles, and the connection is encrypted. It has not been tried on Windows.

![The Team server page, with a join code made](../images/team-server.png)

## Share from the app

**Settings > Team server > Share this PSA with my team.** That computer must stay on with the app
open. Make a code for each other computer on the same page.

## Or run a server

```sh
psa-server --data DIR                 # serve DIR/psa.db, made if missing
psa-server --data DIR --enroll NAME   # a code for one computer
```

## Join

On the other computer, choose **Join a team server** under the sign-in form and type the address
and the code. A code works once, within 24 hours. On a new installation, see
[first run](first-run.md#signing-out-and-joining-a-team).

When someone else changes something, the Dashboard, Queue, Schedule, ticket page and Team server
page read it again by themselves. Open other pages again to see the change.

More, including what is and is not protected: [the team server guide](../team-server.md). Keep the
server on a private network or a VPN.
