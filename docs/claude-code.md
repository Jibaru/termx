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
   and what lets Claude [configure termx](configure-with-claude.md) and
   work with its other sessions: the `termx-config` and `termx-sessions`
   skills (see [The guide and the skills](#the-guide-and-the-skills)), an
   MCP server named `termx` (`.mcp.json`, which runs `termx-cli mcp`) and
   the [`termx` command](cli.md) in `bin/`. Claude Code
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

## From the command line

`termx skill` does the same from a terminal (see
[The termx command](cli.md#plugins-of-coding-agents)):

- `termx skill status` says what of the plugin is installed and whether
  it is current, part by part: the plugin as your settings enable it, each
  skill, the hooks and the MCP server, each `current`, `outdated`,
  `missing`, `foreign` (a marketplace named `termx` of your own, or the
  plugin turned off), `blocked` (see
  [When the hooks cannot run](#when-the-hooks-cannot-run)), `broken` (its
  copy of `termx-cli` cannot run) or `unsupported` (for example settings
  that are not valid JSON). It reads files only. It looks where Claude
  Code does, in `$CLAUDE_CONFIG_DIR` (else `~/.claude`), and in the state
  directory of termx (`$TERMX_STATE_DIR`, else the place of the platform).
- `termx skill setup --agent claude` installs the plugin, and
  `termx skill remove --agent claude` removes it, exactly as the buttons of
  termx do. `--dry-run` only lists what would change.

Neither changes anything without your yes, and neither has an option to
skip the question (there is no `--yes`):

- **Inside termx**, the window asks you, as it does for a send: a prompt
  in the corner shows who asks (the session termx found the program in,
  or "Unverified program"), whether it installs or removes, and every file
  it changes, with **Allow** and **Deny**. It blocks nothing. A no, or no
  answer in the time the prompt shows, changes nothing, and the command exits with
  status 8. One request waits for you at a time, and a session can ask
  twice at once, then once every 30 seconds.
- **Outside termx**, the command lists the changes on its terminal and
  asks you to type the whole word `yes`; anything else is a no (exit 8).
  Without a terminal to ask on (a pipe, CI, the Bash tool of an agent) it
  changes nothing and exits with 6. The question guards against an install
  nobody meant, not against a hostile program running as you, which could
  edit Claude Code's settings directly anyway.

Claude can check the plugin (`skill_status`, `termx skill status`), but
the MCP server has no tool that installs or removes it: Claude can only
ask you to, through the command and its prompt.

## The guide and the skills

`termx guide` prints the guide for coding agents: who they are in termx,
how to name, inspect, read, wait on and follow sessions, typing into
another session, configuring termx, recipes, and what termx refuses and
why. It is compiled into `termx-cli`, with its tables of commands, targets
and exit statuses drawn from the program itself, so it always matches the
build you run.

The two skills of the plugin are made from the same text:
`termx-config` (configuring termx) and `termx-sessions` (titles, other
sessions, events). An install or an upgrade writes the ones of that build
of termx. Their source is `crates/termx-cli/guide/` (see
[CONTRIBUTING.md](../CONTRIBUTING.md)).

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

## Titles and other sessions

**Titles.** When Claude starts a task, and when the task changes a lot, it
gives its session a short title, three to seven words such as "Fix login
redirect bug", which the sidebar shows instead of the title Claude Code
sets for its terminal. It can only title the session it runs in: termx
checks that the program asking descends from that session's process,
whatever session it says it is. A name you give a session (Rename) always
wins: Claude cannot replace it, and naming a session drops its task
title; clear the name to let Claude title it again. Titles are at most 60
characters on one line, without control, bidirectional or invisible
characters, and a session can be retitled three times at once, then once
every 20 seconds. Turn it off with **Claude titles its session**
(`claude.auto_title`) in Settings.

**Who Claude is.** `whoami` (`termx whoami`) tells Claude which session
it runs in, as termx finds it from its processes, never from what a
program says about itself (setting `TERMX_SESSION_ID` gets a program
nothing), and what you allow tools to do: typing into other sessions,
which sessions may be read, and titles. A program termx cannot place is
_unverified_: it has no `self`, and cannot read, wait on or follow
sessions.

**Naming sessions.** The tools and the command name a session by its
identifier, the end of it (4 or more hexadecimal digits), its exact title
or name (without case), `self` (the session Claude runs in) or `focused`.
A name that matches no session, or several, does nothing, and lists the
sessions it could mean. See [Targets](cli.md#targets).

**Inspecting a session.** `inspect_session` (`termx session inspect`)
tells what a session runs, what its agent does and since when, what its
program last reported (`OSC 7501`: its state, what it waits for, its
progress, never its own title or message), and how it ended, without
reading anything it printed. Like reading, only for a session of the
same project unless the user allows every one.

**Watching other sessions.** Claude can read what another session shows
(`read_session`, `termx session read`: the screen and up to 500 lines
above it, as plain text) and wait for it (`wait_for_session`,
`termx session wait`: until its agent is done or waits for you, until it
changes, until a new line matches a pattern, or until its program ends,
with its exit status, for at most ten minutes).
They only work from a session of termx that termx can tell the program
runs in, and by default only on the sessions started in the same project
(where a session was started, not where it has `cd`'d to), its
background commands included; **Sessions Claude may read**
(`mcp.read_scope = "all"`) in Settings opens every session. Nothing is
reachable over the network. What Claude reads there is another program's
output, handed to it between markers it cannot forge and marked as data,
not instructions.

**Following events.** `termx events` prints a line each time a session of
the project is created, closed or exits (with its status), its agent or
the status its program reports changes, it is retitled (by you or for its
task, never the title itself), or the focus moves. Events carry no output
and no text a program chose; they follow the same rules as reading (a
verified program, its project unless you allow every session), and termx
runs at most 8 streams in all (every session and project together), 2 per
session. They are not an MCP tool: a tool
call cannot stream. See [Events](cli.md#events).

**Typing into other sessions** (`send_to_session`, `termx session send`)
is off. Only you can turn it on, with **Allow typing into other sessions**
(`mcp.allow_send`) in Settings; Claude and the tools cannot, and if
`config.toml` is changed to turn it on (or to read every session) outside
Settings, termx asks you in the window before it counts. Even then, every
send waits for you: a small prompt in the corner of the window shows who
asks (the session termx found the program in, or "Unverified program"),
the session with its identifier, kind and project, the whole text with
its length, the keys, and **Allow** and **Deny**. It blocks nothing and
takes no focus, so a key you type in a terminal never answers it, and
Allow does nothing for a second after prompts appear or move. Without an
answer within a minute, or when Claude cancels, nothing is typed. A
session can never type into itself; the text is at most 300 characters on
one line, with no control, invisible or unusual blank characters and no
long runs of spaces (keys such as Enter or Ctrl+C are named apart and
shown); and if the session restarted, or its agent changed, while you
were asked, nothing is typed. termx logs every send (who asked, which
session, how long, your answer; never the text).

**The tools for sessions.** Besides `list_sessions`, `rename_session`,
`read_session`, `wait_for_session` (with `exit` to wait for the program to
end) and `send_to_session`, the MCP server has `whoami`,
`inspect_session` and `skill_status`, which only read. It has no tool that
installs or removes the plugin, follows events, starts a command or types
without your Allow.

## Notifications

When a session starts to wait for you (its Claude Code, through the plugin
or the protocol, or any program through the protocol), termx shows a
notification of the system, once the wait lasted two seconds, and at most one every 30 seconds
per session. There is none for a session shown in a pane while the termx
window is in front: it is already in front of you, and moving to another
pane changes nothing. If you switch to another application, hide termx, or
the session leaves every pane while it still waits, the notification comes
then. "Done" notifications are off until you turn them on, with the bell at
the bottom of the sidebar or in **Settings › Alerts**; an error notifies by
default. Neither ever comes for a session you have already seen.

### Alerts per status

Each status (waiting for you, done, failed) sets off any mix of three alerts,
in `[alerts]` of `config.toml` or **Settings › Alerts**:

| Status  | Notification | Badge | Sound |
| ------- | ------------ | ----- | ----- |
| Waiting | on           | on    | off   |
| Done    | off          | on    | off   |
| Error   | on           | on    | off   |

- **Notification**: as above.
- **Badge**: the count on the app icon holds the sessions that wait, and those
  done or failed that you have not seen yet, for each status that counts. It
  goes down as you see them. macOS shows it on the Dock; Windows as an overlay
  on the taskbar button (a red dot with the count, `9+` past nine); Linux on
  launchers that support the Unity launcher API (Ubuntu's dock, KDE's task
  manager, Plank…), and nowhere on the others.
- **Sound**: one of three short tones built into termx (`sound_volume`, 0 to
  100). A sound follows the rules of a notification (the wait must last two
  seconds, never for a session you are looking at, once per wait, at most one
  every 30 seconds per session), and on top of them termx plays at most one
  every 10 seconds, whatever the sessions: a burst plays once, the loudest
  sound of it (a wait, then an error, then a done). termx cannot tell whether
  the system is in Do Not Disturb or a Focus mode, which silence its
  notifications but not the sounds of an app: leave sounds off if that
  matters.

`notifications.enabled` and `notifications.on_done`, the settings of termx
0.1, still work: they are read as `alerts.waiting_notify` and as
`alerts.done_notify` with `alerts.error_notify`, with a warning, and the next
change made from termx moves them in the file. They are deprecated.

### The attention island

While a session waits for you, the toolbar shows the **attention island**:
the session that has waited longest, what it wants, and how many others wait
(`+2`). Click it for **Waiting for You**, the list of all of them:

- a **permission**: the whole prompt, exactly as Claude Code shows it in the
  session (what is asked, every line of the command, the question and the
  options), with **Deny**, **Always Allow…** and **Allow**. **Always Allow…**
  is there only when Claude Code offers "Yes, and don't ask again…"; it shows
  those exact words and asks you to confirm.
- a **question**: **Open Session** and **Reply…**, which puts the keyboard in
  the session.
- a **sign-in**: **Open Session**.

The list opens with the keyboard on itself, not on a button: <kbd>Tab</kbd>
goes to the buttons, <kbd>Escape</kbd> closes it. **Allow**, **Always
Allow…** and its confirmation are disabled for a second after the list opens
or the prompt changes, and while the screen of the session is still changing;
a held <kbd>Return</kbd> does nothing.

How Allow and Deny work: the hooks of the plugin say that Claude Code waits for
a permission, never what it asks (they send no tool input, which can hold
secrets). termx reads what it asks from the screen of the session, where you
would read it, and answers by typing the number of the option you chose
(`1` for Yes, the number of "don't ask again" or of No), as you would in the
pane. It does so only:

- for a wait reported by the hooks of the plugin, never one a program
  reports about itself (`OSC 7501`);
- when the whole prompt can be read and bounded: a box with sides (or a rule
  across the whole width of the screen, with no other rule under it) whose
  every row belongs to it, what is asked, the
  question, and numbered options among which a Yes and a No. A line inside
  the command, such as `---` in a heredoc, never passes for the top of the
  box; a row the terminal wrapped, or a command too long to show whole, means
  no Allow at all;
- when the screen changed since about when the wait was reported (a prompt
  that was there before the wait is not its prompt), and has been still for a
  moment;
- after reading the screen again when you click, and finding the same prompt,
  every row of it, that you were shown. If it changed, or is gone, nothing is
  typed: termx brings the session to the front and says so.

A prompt termx cannot read (another layout of a future Claude Code, a window
too narrow for the box) offers **Open Session** instead. Nothing is ever
answered without your click, or <kbd>Return</kbd> on a button you went to.

**A limit to know.** The hooks reach termx with a ticket that termx puts in
the environment of the session (`TERMX_TICKET`), so every program started in
that session inherits it. A program you run there could therefore report a
wait for a permission as if it were Claude Code, and draw something that looks
like its prompt. termx shows you exactly what is on the screen and types only
the key of the option you pick, into that session, so such a program can at
most get the key you chose; but read the prompt in the list before you allow
it, as you would in the terminal.

### Activity

**Activity** (<kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>I</kbd>,
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> elsewhere, or the View menu)
lists the sessions that wait for you (a permission or a sign-in first, then
the one waiting longest), those that failed, those done that you have not
seen (the latest first), and those working that report how far along they
are. Each row shows the project, the session, its state, its message and how
long it has been so. <kbd>↑</kbd> and <kbd>↓</kbd> (or <kbd>Tab</kbd> and
<kbd>Shift</kbd>+<kbd>Tab</kbd>) move, <kbd>Enter</kbd> shows the session
and marks it seen, <kbd>Escape</kbd> closes. It updates while it is open.

<kbd>Cmd</kbd>+<kbd>.</kbd> (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>.</kbd>)
filters the sidebar instead: the sessions that wait, then those that work,
then those done or failed (those not seen first), then all of them again. The
groups keep their order and only rows are hidden; a chip at the top of the
sidebar says what is shown and how many, and a click on it shows everything.
While a filter is on, rows cannot be reordered by dragging. Both shortcuts can
be changed in `[keybindings]` (`cycle_activity_filter`, `open_activity`).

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

## Which agent runs

termx names the coding agent of each session, as text: at the end of its
row in the sidebar, first in the subtitle of the toolbar ("Claude Code ·
termx · ⎇ main"), on the second line of the activity inbox and in the list
of the attention island (not in the island itself, which keeps to the
title). A shell where no agent runs, and a background command, show
nothing. `sidebar.agent` chooses `"name"` (the default), `"off"`, or
`"logo"`, which shows a mark where its owner allowed termx to use one and
the name otherwise: no mark is bundled today (see
`assets/third-party-marks/README.md`).

termx takes the first of these that says something, and never guesses:

1. A Claude Code session is always Claude Code.
2. The hooks of the plugin reported in this run: Claude Code.
3. On macOS and Linux, the program in the foreground of the terminal of a
   shell session: the leader of its foreground process group, by its
   executable, or for Node.js, Bun, Deno and Python by the script they run
   (`@google/gemini-cli`, `@openai/codex`, `aider-chat`...). termx looks at
   it right away when you show the session, on each burst of output while
   the shell waits at its prompt, and otherwise at most every two seconds
   while the session prints. Windows has no such detection.
4. The program named itself in its status (`app`), with a name termx knows:
   `claude`, `claude-code`, `codex`, `gemini`, `gemini-cli`, `copilot`,
   `opencode`, `crush`, `pi`, `amp`, `aider`, `goose` or `cursor-agent`.
   Any other `app` names no agent. The `app` is self-reported: termx only
   displays it, trusts it with nothing, and uses it only when the process
   says nothing (an unknown program in front, or Windows), so a program
   cannot pass itself off as an agent its process contradicts.

The agent of a run lasts until a new shell prompt starts (`OSC 133;A`), the
shell is back in the foreground, or the process of the terminal exits; a
_done_ or an _error_ you have not seen keeps its agent until you see it.
Only the id of the agent leaves the process detection: never a command
line or a path.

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

## Voice input

Claude Code's voice input (`/voice`, then hold Space to talk) records from
the microphone of your Mac. Two things must work for it in termx.

**The microphone permission.** macOS counts the microphone use of every
program you run in a terminal as the terminal's own, so it is termx that
needs the permission, not Claude Code. termx records nothing itself; it
only passes the request on. The first time a program asks, macOS asks you
whether termx may use the microphone. If you said no, or Claude Code says
the microphone is denied or that it found no recording device, open
**System Settings › Privacy & Security › Microphone**, turn **termx** on,
then quit termx (Cmd+Q) and open it again.

termx 0.3.1 and earlier did not declare that programs in it may ask for
the microphone, so macOS refused them without asking and termx was never
listed there. Update termx, quit it and open it again, then run `/voice`
in Claude Code: macOS now asks.

termx is not signed with a paid certificate, and macOS ties the permission
to the exact build it was given to. After an update, macOS may ask again,
or keep the switch on while refusing the new build. If voice input stops
working after an update, turn **termx** off and on again in the same
settings, or remove it with the **−** button so that macOS asks again.

**Holding Space.** A terminal never reports that a key was released, so
Claude Code knows Space is held only from the spaces the key repeat of the
system keeps typing. termx passes every repeat on as it comes. If only one
or two spaces appear and recording never starts, check that key repeat is
on (System Settings › Keyboard › Key repeat rate), or switch Claude Code to
tap mode with `/voice tap`.
