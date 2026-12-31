# Agents (#131)

An agent is a program that reads the PSA: Claude, Hermes, a script. It uses `psa`, a command line
that is also an MCP server. **It can only read.** Writing waits for the audit log (#123).

## Letting one in

1. In the PSA: **Settings > Team server**. Working alone, choose **Let agents on this computer
   read it**; that listens on 127.0.0.1 only. A shared PSA or a `psa-server` needs nothing more.
2. Under **Agents**, give it a name and a role, and make a code (once, within 24 hours).
3. Where the agent runs, type the line shown: `psa connect 127.0.0.1:47320 ABCD-EFGH-JKLM`.

Agents work while the PSA (or `psa-server`) is running.

## Using it

    psa help                         every read
    psa tickets --which breached
    psa ticket 1042
    psa client "Acme Dental"
    psa owed --json

MCP, for Claude Code: `claude mcp add psa -- psa mcp`. The tools have the same names with `psa_`
in front (`psa_tickets`). A second PSA is a second profile: `psa --profile sample connect ...`.

**From WSL to a PSA on Windows:** WSL cannot reach Windows' own 127.0.0.1. Use the Windows program,
`psa.exe`, from WSL; it runs on the Windows side.

## What holds it back (all on the server)

- **Its own user.** Making the code makes a user (`agent-claude`) without a password, so nobody can
  sign in as it. The agent is known by its certificate, as an enrolled computer is, and the server
  takes the user from the enrolment. Deactivating the user, or Remove, stops it at its next request.
- **A list of reads.** `guard::AGENT_READS` is checked before the role guard and holds for every
  role, Admin too. A command not on it is refused, so a new command is closed until someone adds it.
  A test calls each one and fails if the data file changes.
- **Its role.** Then the same check as for a person.
- **A log.** Each request goes to `agent-log.jsonl` in the server's settings folder (one older
  file is kept), with the agent, the command, its arguments and any refusal.

## Worth knowing

- What an agent reads goes to whoever runs its model. Give it the smallest role that does the job.
- Ticket text is written by outsiders and could try to give an agent orders. The MCP server tells
  the agent so. That is advice to a model, not a guard; reading only is what limits the harm here,
  but an agent that also has other tools (email, a shell) could still be talked into misusing those.
- Its user appears in lists of people, such as a ticket's assignee.
- Its key is in the user's settings folder (`psa-cli`), readable by that user only.
