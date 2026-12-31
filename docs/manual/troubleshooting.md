# Troubleshooting

This page lists messages the app shows and what they mean. Text in quotes is what the app shows;
the parts in braces, such as a name, change.

## The team server cannot be reached

When the app starts and the team server it was joined to does not answer, it says so, with the
address and the reason. **Try again** tries once more. **Work on this computer only** opens your
own data file instead. Make sure the server computer is on, the server is running and the
address is right ([working as a team](team.md)).

## The data file cannot be opened

PSA Live says why the file did not open, and lets you enter nothing. Check the reason. If another
copy of the app has the same file open, close it: two apps on one file both run the server's
schedule.

## "This data file is from a newer version"

The file was made or upgraded by a newer build than the one you are running. This build refuses
to open it, so nothing is changed. Install the newer build. Do not copy or change the file to get
around this.

## "Could not back up the data file before upgrading it"

A file from an older build is copied first, to `psa.db.layout<N>-backup` beside it, and only then
upgraded. If the copy fails, the upgrade does not start and the file is left as it was. Check the
disk has room and that nothing else has the file open. The reason for backing up before an upgrade
is on [the releasing page](../releasing.md).

## "Your role can look at this but not change it."

Your role may see the page but not change it. Ask an administrator to give the role the change
permission, or to make the change for you.

## Something is missing from a list or page

The figures are read when you open a screen. Other people's changes show up when you open the
page again, not while it is open ([what is missing](../rune.md)). On the Dashboard, the Queue, the
Schedule, the ticket page and the Team server page they do show by themselves in team mode.

If a figure is missing altogether, the roles on your account may not allow it. The Dashboard
says so when nothing is allowed.

## A connector is failing

The Dashboard shows a banner with the connector's reason, and **Open** goes to its page. On the
page, use **Test connection** to check the connection, and read the **Run log**. None of the
connectors has been tried against a real account ([integrations](integrations.md)).

## Saving a file

- "PSA cannot save … If the PDF is open in a viewer, close it; or choose another folder in
  Settings, Documents." Close the file in the other program, then save again.
- "The file chooser could not be shown." The computer's file dialog did not open. On Linux the
  dialog needs your desktop's XDG portal, which has not been tried on a real desktop.
- "Could not open it: …" The file was saved but could not be opened. Use **Show in folder** to
  find it.

## Problems with files that PSA reads

- "PSA cannot read … " The file chosen for the company logo could not be read.
- "That file is too large for a logo." Choose a smaller PNG or JPEG.

## Reporting a problem

Open an issue on the project's repository. Say which commit you built, which system you used,
whether the app was solo or team, and your role. Use invented records, and remove passwords and
join codes from what you paste. Do not report security problems in an issue: see
[SECURITY.md](../../SECURITY.md).
