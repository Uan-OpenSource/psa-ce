# Reporting a security concern

Do not describe a security problem in a public or shared issue. Use the repository's private vulnerability reporting (the **Security** tab) if it is turned on. If it is not, ask the repository's owner for a private channel without describing the finding.

Do not post sensitive details in issues, pull requests or CI logs.

Include the commit or build, the operating system, solo or team mode, the role needed, the impact and a small reproduction with invented data. Never attach customer databases, recovery files, credentials, enrollment codes or unredacted screenshots. If a credential was exposed, revoke it and tell the owner promptly.

This is pre-release software. Report problems against the current main branch and name any older builds you confirmed are affected.

Application sign-in is not disk encryption: restrict access to database files and backups. Keep team servers on a private network or a VPN; see the [team server guide](docs/team-server.md).
