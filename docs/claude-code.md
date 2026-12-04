# Claude Code in termx

termx shows what each Claude Code session it hosts is doing: working,
waiting for your permission, a sign-in or your answer, done, or failed. It
learns it from two places, and needs neither:

- a small Claude Code plugin of its own, whose hooks report each event of
  Claude Code, which it installs only if you say yes;
- what Claude Code (2.1.295 and later), or any other program, writes about
  itself in its own output: the Program Status Protocol, `OSC 7501`. See
  [Programs that report their own status](#programs-that-report-their-own-status).

Without either, termx is a plain terminal for Claude Code.

## What installing changes

termx asks once and shows the list below before changing anything.

1. It writes the plugin into its state directory (see
   [What termx remembers](state.md)), in `claude-plugin/`: a manifest, a
   `hooks/hooks.json`, a copy of `termx-cli` (the program the hooks run),
   and what lets Claude [configure termx](configure-with-claude.md): the
   `termx-config` skill, an MCP server named `termx` (`.mcp.json`, which
   runs `termx-cli mcp`) and the `termx` command in `bin/`. Claude Code
   starts that server in every session by itself, without a separate
   approval; whether you are asked before each of its tools runs is up to
   your permission mode, and termx adds no permission rules.
2. It adds two entries to your Claude Code user settings,
   `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`):

   ```json
   "extraKnownMarketplaces": {
     "termx": { "source": { "source": "directory", "path": "<state dir>/claude-plugin" } }
   },
   "enabledPlugins": { "termx@termx": true }
   ```

   These are the same entries `claude plugin marketplace add` and
   `claude plugin install` write. The Claude Code documentation describes
   `extraKnownMarketplaces` with a `directory` source for project settings;
   that Claude Code also picks it up from your user settings rests on a
   check with Claude Code 2.1.321, not on the documentation. Everything else in the file, your own
   hooks included, stays exactly as it was, with its formatting. Before
   the first change termx copies the file to `settings.json.termx-backup`.
   A file that is not valid JSON, a read-only file, or a link to a file
   that does not exist is left alone and termx says so.

   If your settings already have a marketplace named `termx` of your own,
   or you turned the plugin off (`"termx@termx": false`), termx installs
   nothing and shows a conflict: that is your choice to make.

Claude Code picks the plugin up in the sessions it starts from then on.

## Removing it

termx records what your settings looked like before it installed, in
`claude-plugin-install.json` in its state directory (readable by you
only). Uninstall from termx then:

- gives the file back byte for byte when you have not changed it since,
  or removes it if termx created it;
- otherwise removes only its two entries, and the objects around them only
  if termx created those;
- never touches a marketplace named `termx` that is not its own, or a
  `false` you set;
- removes what Claude Code recorded about the plugin, only when Claude
  Code recorded it for termx's directory, the data folder Claude Code made
  for it (`plugins/data/termx-termx`) when it is empty, and the plugin
  directory, skill, MCP server and `termx` command included.

You can also turn the plugin off in Claude Code with `/plugin`.

## When the hooks cannot run

Organisations can set `allowManagedHooksOnly` (or `disableAllHooks`) in
the managed settings of Claude Code, and you can set `disableAllHooks` in
yours. Claude Code then silently skips the hooks of the plugin. termx
reads those settings and shows the plugin as _blocked_ instead of
pretending it works.

## What the hooks send

Inside a terminal of termx, each hook sends termx: the name of the event,
the identifier of the conversation (so that Resume continues it), the type
of a notification, the source or reason of a session start or end, the
identifier of a subagent, the process number of Claude Code, and the tool
name only for `AskUserQuestion` and `ExitPlanMode`. Never your prompt, a
command, a file, a tool's output, a message, a path or the transcript.

They send it over a local socket that only your user can open (a Unix
socket with mode 0600, or a named pipe restricted to your user on Windows),
with a secret drawn for each run of termx. Nothing leaves your machine.

Outside termx (another terminal, CI, `claude -p`) the hooks find none of
termx's variables and exit at once, silently. They never block Claude
Code: all but `SessionEnd` run asynchronously, and the program gives up
after 250 ms reading its input and 300 ms waiting for termx.

## Upgrades

The plugin carries the version of termx and of its own format. A termx
that finds the plugin of another version rewrites the plugin directory, and
only it: your settings are not touched again. This is how an install made
before the skill and the MCP server existed gets them.

## Notifications

When a session starts to wait for you (its Claude Code, through the plugin
or the protocol, or any program through the protocol), termx shows a
notification of the system, once the wait lasted two seconds, and at most one every 30 seconds
per session. There is none for a session shown in a pane while the termx
window is in front: it is already in front of you, and moving to another
pane changes nothing. If you switch to another application, hide termx, or
the session leaves every pane while it still waits, the notification comes
then. "Done" notifications (and those of a program that
reports an error) are off until you turn them on, with the bell at the
bottom of the sidebar, and never come for a session you have already seen.

On macOS termx asks the system for permission when you install the
integration (or before its first notification). If you said no, or turned
termx off in System Settings › Notifications, the bottom of the sidebar
says so, with a link to those settings. **Send test notification**, behind
the bell, asks for one at once, to check.

## Programs that report their own status

A program can tell its terminal what it is doing by writing an escape
sequence, `ESC ] 7501 ; … ST`, in its output: the Program Status Protocol.
Claude Code does since 2.1.295 (its changelog says terminals that implement
the protocol can show whether it is working, waiting on you or done; it
does not say more about what it sends). termx reads it in the output of
every session, Claude Code, shell or background command, whether or not the
plugin is installed, and leaves it in the output, where xterm.js ignores it.

What termx understands:

| The program says                       | termx shows              |
| -------------------------------------- | ------------------------ |
| `state=working`                        | Working                  |
| `state=blocked` with `kind=permission` | Needs permission         |
| `state=blocked` with `kind=auth`       | Needs sign-in, as loud   |
| `state=blocked` with `kind=question`   | Waiting for input        |
| `state=blocked` with no kind           | Waiting for input        |
| `state=done`                           | Done                     |
| `state=error`                          | Error, in red            |
| `state=idle`                           | Idle, neutral            |
| `state=clear`                          | Removes what it reported |

With it, `progress` (0 to 100) shows as a ring that fills and a percentage,
`msg` as one line under the row of the session and in the header of its
pane, and `app` (the name of the program) next to it. A program can report
for several parts of its work at once with `id` (`build`, `build/test`): the
part that matters most to you speaks for the session (a part that waits
first, then one that failed, then one that works, then one that is done).
Clearing a part clears the parts beneath it. termx keeps at most 256 parts
per terminal, dropping the one updated least recently.

termx answers a program that asks whether it speaks the protocol
(`ESC ] 7501 ; ? ST`), with the states and kinds above, and nothing else
from a report is ever written back to the program. The changelog of Claude
Code does not say whether it asks before it reports; termx works either
way.

### Untrusted output

Whatever a program prints is untrusted, so termx refuses a report whole when
it is longer than 4096 bytes, when a field is longer than its limit, when
its text (`msg`, `title`) is not valid base64 of UTF-8, or when that text
holds a control character. The message it shows has the characters that
could reorder or hide text removed, is cut to 200 characters, and is only
ever shown as text, never as HTML. Notifications say what termx knows in
its own words ("Waiting for you to sign in"), with the project and the name
you gave the session, or its number in the sidebar, never a title or a
message the program set; a program is held to the same limits as
Claude Code (see [Notifications](#notifications)), so it cannot notify more
than once per wait, nor more often than once every 30 seconds per session.

## The plugin and the protocol together

Once a program reports through the protocol, its reports are the authority
on what it does. While its session holds a report that still holds,
anything but a done or an error you have already seen, termx shows that
report, whatever the hooks say. The hooks then only give what the protocol
cannot: the conversation to resume, and the process of Claude Code to
watch. When the program has nothing left to say (it never reported, or
what it reported ended, was cleared or was seen), termx shows what the
hooks say.

The hooks are not compared with the reports by their time: hooks run in
processes of their own and say nothing when you interrupt Claude Code, so a
hook that ran just after the program said _idle_ would bring back a
_working_ that nothing ends.

## How long a state lasts

- **Working and waiting** end when the program's process exits, when the
  process of Claude Code that the hooks named is gone, or when the shell
  prints a new prompt, if it marks its prompts (`OSC 133;A`, which shells
  with shell integration print). The plugin's state ends the same way.
- **Done and Error** stay, even after the process exits, until you have
  seen the session: you pressed a key, clicked or pasted in its terminal
  (the answers the terminal itself gives a program, and the window gaining
  or losing the focus, do not count), clicked into its pane, or picked it
  for the focused pane. Resizing or splitting panes does not count. They
  are then dimmed, and ask for nothing, until the next report.
- **Idle** stays until it is replaced, and goes with the process or when
  the shell prints a new prompt. An idle alone never hides a wait the
  plugin reports (a permission, a question, a sign-in): a stray idle left
  by another program cannot swallow it.
- A full reset of the terminal clears everything a program reported.
  Stopping or restarting the session forgets everything. Nothing of it is
  saved.

The protocol has no heartbeat: a program says what it does once, and that
holds until it says something else or one of the rules above applies.

### When termx does not know

While Claude asks for permission, the row says so until the tool runs,
the turn ends, or you answer in the terminal (Enter, a number, or Escape).

termx never guesses from the screen. The hooks say nothing when you
interrupt Claude Code, so whenever what termx shows comes from the plugin,
it keeps one safety net: if it says it is working and then nothing is heard
and nothing is printed for 60 seconds, the state becomes _unknown_. What a
program reports through the protocol is never guessed about: a program
that reports says _idle_ when it is interrupted. Whatever the source, when
the Claude Code process the hooks named is gone without saying goodbye,
what the hooks said becomes _unknown_.
