# Command line and assistants

`psa` reads your PSA from a terminal. It is also an MCP server, so an assistant can use the same
reads. It can change nothing.

The PSA Live installer includes `psa.exe`, and the Linux package comes with `psa`. Otherwise
[build it](../building.md).

1. In the app: **Settings > Team server**. Working alone, choose **Let agents on this computer
   read it**.
2. Under **Agents**, give a name and a role, and make a code.
3. Run `psa connect 127.0.0.1:47320 ABCD-EFGH-JKLM` with your code.

```sh
psa help
psa tickets --which breached
psa client "Acme Dental"
psa owed --json
claude mcp add psa -- psa mcp
```

The app or the server must be running. What an assistant reads goes to whoever runs its model, so
give it the smallest role that does the job.

All reads, the limits and the log: [the agents guide](../agents.md).
