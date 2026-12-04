---
default: minor
---

# Show what programs report about themselves (OSC 7501)

termx now reads the Program Status Protocol (`OSC 7501`) in the output of
every session: Claude Code 2.1.295 and later, and any other program, can say
that it works (with a progress), waits for a permission, a sign-in or an
answer, is done or failed. The sidebar and the header of the pane show it,
with the program's one-line message, with or without the Claude Code plugin.
When the plugin also reports, what the program says about itself wins.

Two new states come with it: **Needs sign-in**, as loud as a permission, and
**Error**. Working and waiting end when the program exits or the shell shows
a new prompt; done and error stay until you have seen the session, then
dim. The 60-second guess that a silent agent stopped working now only
applies to what the plugin reports, never to a program's own report.

Reports are untrusted: oversized ones, invalid ones and text with control
characters are refused, messages are shown as plain text, and notifications
keep their limits and never use a title the program set.
