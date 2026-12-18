# The termx command

`termx` configures and drives the termx you run in, from a terminal of
termx: for you, in a shell, and for a coding agent such as Claude Code,
through its Bash tool. It is the program `termx-cli`, which termx ships
next to itself; the Claude Code plugin puts it on the `PATH` of Claude
Code as `termx`, and its MCP server (`termx-cli mcp`) offers most of the
same operations as tools (see [Claude Code in termx](claude-code.md)).
The command and the tools go through the same checks in termx: neither can
do more than the other.

`termx guide` prints the guide written for coding agents: what termx lets
them do, how, and what it refuses. It is compiled into the program, so it
always matches the commands of that build. `termx --help` and
`termx <command> --help` list every option.

## Inside and outside termx

Inside a terminal of termx, every command talks to its window over the
local socket of that run (see [The socket protocol](protocol.md)), with
the variables termx gives its terminals (`TERMX_SOCKET`, `TERMX_TICKET`,
`TERMX_SESSION_ID`).

Outside termx there is no window to talk to, and nothing outside termx
may drive it:

- `termx config` works on `config.toml` directly (in `$TERMX_CONFIG_DIR`,
  else the configuration folder of termx), through the same checks; see
  [Configuring termx with Claude](configure-with-claude.md).
- `termx guide`, `termx skill show` and `termx skill status` read files
  only, and work anywhere.
- `termx skill setup` and `termx skill remove` ask on the terminal (see
  [Plugins of coding agents](#plugins-of-coding-agents)).
- Every other command says that it needs termx and exits with 3.

## Output

Every command prints text for people by default. With `--json` it prints
one JSON document on standard output (one per line for `termx events`), for
programs. A refusal is then

```json
{ "error": { "kind": "ambiguous", "message": "...", "details": { "candidates": [] } } }
```

on standard output too, and the exit status says what happened (see
[Exit status](#exit-status)). Without `--json`, errors and warnings go to
standard error.

## Commands

| Command                                                                     | What it does                                                                                        |
| --------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `termx config get [KEY]`                                                    | Prints the configuration in effect, or one key or table of it.                                      |
| `termx config set KEY VALUE [--dry-run]`                                    | Changes one key. The value is read as JSON when it is (`16`, `true`, `"x"`, `[..]`), else as text.  |
| `termx config unset KEY [--dry-run]`                                        | Removes a key from the file: it takes its default again.                                            |
| `termx config path`                                                         | Prints the path of the configuration file.                                                          |
| `termx config validate [FILE]`                                              | Checks a configuration file (the one in use by default).                                            |
| `termx config schema`                                                       | Prints the JSON Schema of the configuration file.                                                   |
| `termx theme list`                                                          | Lists the themes; the current one is marked with `*`.                                               |
| `termx theme preview NAME [--seconds N]`                                    | Shows a theme for a while without saving it.                                                        |
| `termx theme keep`                                                          | Saves the theme being previewed.                                                                    |
| `termx theme revert`                                                        | Ends the preview now, without saving it.                                                            |
| `termx theme set NAME`                                                      | Saves a theme.                                                                                      |
| `termx keys list`                                                           | Lists the actions, their keys, and the keys that cannot be bound.                                   |
| `termx keys set ACTION KEY`                                                 | Binds a key to an action.                                                                           |
| `termx keys reset ACTION`                                                   | Gives an action its default key back.                                                               |
| `termx session list`                                                        | Lists the sessions: identifier, kind, state and title.                                              |
| `termx session new [--kind claude\|shell] [--cwd DIR] [--name NAME]`        | Opens a shell or Claude Code session and shows it. Never a command. `--name` gives it a task title. |
| `termx session rename [TITLE]`                                              | Titles this session after its task; without a title, removes it. Never over a name you gave it.     |
| `termx session inspect TARGET`                                              | Shows a session: what it runs, what its agent does, what its program last reported, how it ended.   |
| `termx session read TARGET [--lines N]`                                     | Prints what a session shows, as plain text: its screen and up to 500 lines above it (default 50).   |
| `termx session wait TARGET [--state S] [--pattern RE] [--exit] [--timeout]` | Waits for an agent state, any change, a new line matching a pattern, or the end of its program.     |
| `termx session send TARGET [TEXT] [--key KEY]...`                           | Types a line and named keys into another session, once you allow it. Off unless you turned it on.   |
| `termx whoami`                                                              | Says which session this program runs in, as termx finds it, and what you allow tools to do.         |
| `termx events [--session TARGET]`                                           | Follows what happens to the sessions of this project, one line per event, until stopped.            |
| `termx guide`                                                               | Prints the guide for coding agents.                                                                 |
| `termx skill show`                                                          | The same as `termx guide`.                                                                          |
| `termx skill status`                                                        | Says what of the plugin of each coding agent is installed, and whether it is current. Changes none. |
| `termx skill setup --agent claude [--dry-run]`                              | Installs the termx plugin of Claude Code, once you say yes.                                         |
| `termx skill remove --agent claude [--dry-run]`                             | Removes it, once you say yes, putting your settings back as they were.                              |
| `termx open PATH[:LINE[:COLUMN]]`                                           | Shows a file in the preview pane, next to this session.                                             |
| `termx notify TITLE [BODY]`                                                 | Shows a notification of the system. At most a few at once.                                          |

Every command also takes `--json`, `--help` and `--version`.

## Targets

The commands that act on a session (`inspect`, `read`, `wait`, `send`,
`events --session`) name it with a target. termx resolves it to exactly
one session before doing anything:

| Target               | Names                                                                                               |
| -------------------- | --------------------------------------------------------------------------------------------------- |
| `s-0123456789abcdef` | the session with this identifier, as `termx session list` prints it                                 |
| `89abcdef`           | the one session whose identifier ends with these hexadecimal digits (4 or more)                     |
| `"Dev server"`       | the one session with this name or task title, when no other session shows it, compared without case |
| `self`               | the session this program runs in, as termx finds it from the processes; never `TERMX_SESSION_ID`    |
| `focused`            | the session the focused pane shows                                                                  |

- A title is compared whole, ignoring case and surrounding blanks: it is
  not a search. A name you typed in the termx window counts, and so does a
  task title (which any program can give a session with
  `termx session rename`, or with `--name` of `termx session new`, which
  sets a task title, not a name). Either counts only when no other session, in any project, shows
  the same text; otherwise the target is ambiguous (exit 7). The title a
  program sets for its terminal never counts. `self` and `focused` are
  keywords, never titles.
- A target that names no session, or several, does nothing: the exit
  status is 7, and `error.details.candidates` lists the sessions it could
  mean, each with `id`, `title` and `project`. An identifier that names no
  session exits with 7 too, where termx 0.3 and older exited with 1.
- Identifiers last as long as the session; titles change. A script
  resolves a name once with `termx session inspect "Dev server" --json`
  and uses the `id` from then on.
- `inspect`, `read`, `wait`, `send` and `events` look for a title or the end of an
  identifier only among the sessions of your project, unless you allow
  every session (**Sessions Claude may read**, `mcp.read_scope = "all"`, in
  Settings).
- `send` never accepts this session itself; an unverified program can
  only name a session by its identifier there.

## Who you are

`termx whoami --json` answers from the processes termx started, not from
what a program says about itself:

```json
{
  "session": { "id": "s-0123456789abcdef", "title": "Fix login redirect bug", "...": "..." },
  "verified": true,
  "project": "app",
  "folder": "~/work/app",
  "termxVersion": "0.3.1",
  "protocols": [1, 2, 3],
  "socketReachable": true,
  "settings": { "allowSend": false, "readScope": "project", "autoTitle": true }
}
```

- `verified: false`: termx cannot tell which session runs the program (it
  was not started by termx, or through something that hides its parent
  processes). It then has no `self`, and may not read, wait on or follow
  sessions. Setting `TERMX_SESSION_ID` changes nothing.
- `socketReachable: false`, exit status 3: termx is not there. `whoami`
  still prints its JSON then, so a script can read it.
- `settings` are what you allow tools to do, settings that only you
  change in termx: `allowSend` (typing into other sessions, still asked
  one send at a time), `readScope` (`project` or `all`) and `autoTitle`.

## Waiting

`termx session wait TARGET` blocks until something happens, at most
`--timeout` seconds (default 120, at most 600):

- `--state done` (or `working`, `waitingForPermission`,
  `waitingForInput`, `waitingForAuth`, `error`, `idle`): until the agent
  of the session is in that state; at once if it is already.
- `--state any`, the default without a pattern: until anything about the
  session changes.
- `--pattern REGEX`: until a new line of its output matches. Output
  printed before the wait does not count.
- `--exit`: until the program of the session ends, at once if it has.
  Not with `--state` or `--pattern`.

The result's `outcome` says why it returned: `state`, `changed`,
`matched` (with the line), `exited` (with `exitCode`), `closed` or
`timedOut`. A wait whose time runs out exits with 1. With `--exit`,
`termx` exits with the status of the program itself (modulo 256; 1 when a
signal ended it, for a nonzero multiple of 256, or when the session was
closed). That status can collide with termx's own (7 is also a target
not found): a script passes `--json` and reads `outcome` and `exitCode`. Ctrl+C ends a wait
with 130. A session may run only a few waits at once (`termx guide` gives the
number).

## Events

`termx events` prints one line per event as it happens to the sessions of
your project, until you stop it. `--session TARGET` follows one session,
and ends when that session is closed. With `--json` each line is

```text
{"type":"session_exited","at":1765000000000,"session":"s-0123456789abcdef","payload":{"exitCode":0}}
```

with `at` in milliseconds since 1970. Without `--json` each line is the
type, the session (`-` for none) and the payload.

| `type`                   | `payload`                                               |
| ------------------------ | ------------------------------------------------------- |
| `session_created`        | `{"kind", "agentId"}`                                   |
| `session_closed`         | `{}`                                                    |
| `session_exited`         | `{"exitCode"}`, `null` when a signal ended it           |
| `agent_state_changed`    | `{"state", "agentId"}`                                  |
| `program_status_changed` | `{"state", "kind", "progress"}`                         |
| `title_changed`          | `{"source"}`: `user` or `task`, never the title         |
| `focus_changed`          | `{}`; `session` is the newly focused session, or `null` |

`agentId` is the coding agent termx found running in the session
(`claude-code`, `codex`...), as `session list` says it, or `null`.

Events are metadata only: never what a session printed, never a title or
message a program chose, the clipboard or a link. Only a verified program
may follow them, and only for its project unless you allow every
session. A session may run 2 streams at once, and termx 8 in all, for every
session and project together; a client
that does not read its lines is dropped.

`termx events` exits with 0 when the one session it followed was closed,
130 when you stop it with Ctrl+C, 6 when it followed one session that you
no longer allow it to read (`scopeChanged`), and 1 when termx dropped it
for not reading or quit.

## Plugins of coding agents

`termx skill` checks, installs and removes the termx plugin of a coding
agent; Claude Code is the only one so far (`--agent claude`). What the
plugin holds and what installing changes is described in
[Claude Code in termx](claude-code.md#what-installing-changes).

- `termx skill status` reads files only. Inside termx it asks the termx
  window, so it reports the Claude Code configuration the window uses;
  outside termx, or with a window too old to answer, it reads the folders
  of its own environment. For each part (the plugin as
  your settings enable it, each skill, the hooks, the MCP server) it says
  `current`, `outdated`, `missing`, `foreign` (another plugin named termx,
  or one you turned off), `blocked` (hooks turned off by policy), `broken`
  (its copy of `termx-cli` cannot run) or `unsupported` (termx cannot tell
  here, for example settings that are not valid JSON). It looks in
  `$CLAUDE_CONFIG_DIR` (else `~/.claude`) and in the state folder of termx
  (`$TERMX_STATE_DIR`, else the place of the platform).
- `termx skill setup --agent claude` and
  `termx skill remove --agent claude` always ask you first, and have no option to skip that:
  - inside termx, the termx window shows who asks, what would change and
    every file, with **Allow** and **Deny**; termx does it with the
    installer of its window. A no, or no answer in the time the prompt shows, is exit status 8. What would
    change is looked at again after your yes, and nothing is done if it is
    not what you were shown.
  - outside termx, the command lists the changes on the terminal and asks you to type the whole word `yes`; anything else (`y` included) is
    a no (exit 8). Without a terminal to ask on (a pipe, CI, an agent's
    tool) it changes nothing and exits with 6. This question guards
    against an install nobody meant; it is not a defence against a hostile
    program running as you, which could fake a terminal, or edit Claude
    Code's settings itself anyway.
- `--dry-run` only prints what would change, and asks nothing.

## Exit status

| Status | Kind                          | Meaning                                                                                                                                                      |
| ------ | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 0      | `ok`                          | done                                                                                                                                                         |
| 1      | `failed`                      | refused or failed; a wait whose time ran out (`outcome: "timedOut"`)                                                                                         |
| 2      | `usage`                       | wrong arguments                                                                                                                                              |
| 3      | `outsideTermx`                | not inside termx, or termx cannot be reached                                                                                                                 |
| 4      | `invalid`                     | the configuration would not be valid: nothing was written                                                                                                    |
| 5      | `rateLimited`                 | asked too often: wait and try again (`details.retryAfterSeconds`)                                                                                            |
| 6      | `requiresUser`                | only you may do it: a setting of Settings (`shell.*`, `editor.*`, `version`, `log.*`, `updates.*`, `mcp.*`), a session you named, a setup without a terminal |
| 7      | `unknownSession`, `ambiguous` | the target names no session, or several (`details.candidates`)                                                                                               |
| 8      | `denied`                      | you were asked and said no, or did not answer in time                                                                                                        |
| 130    | `interrupted`                 | interrupted with Ctrl+C                                                                                                                                      |

`termx session wait --exit` exits with the status of the program of the
session instead (modulo 256; 1 when a signal ended it or for a nonzero
multiple of 256): read `exitCode` with `--json`. Statuses 0 to 6
mean what they meant in earlier versions of termx; a refusal of a kind this
table does not list is 1.

## Examples

```sh
# Who am I, and what may I do?
termx whoami --json

# Wait for another Claude Code session to finish, at most ten minutes.
termx session wait "Refactor parser" --state done --timeout 600

# Wait for a dev server to be ready, then look at it.
termx session wait "Dev server" --pattern 'listening on|ready in' --timeout 120
termx session read "Dev server" --lines 20

# Did the test run pass? The exit status is the test run's.
termx session wait Tests --exit --timeout 600

# What does a session do, without reading what it printed?
termx session inspect 89abcdef --json

# React to the project while working.
termx events --json

# Answer a prompt in another session, once you allow it in the window.
termx session send Server y --key enter

# Is the Claude Code plugin installed and current?
termx skill status
termx skill setup --agent claude --dry-run
```

## What is not possible

Some things are left out on purpose, and no option turns them on:

- **Running a command.** `termx session new` opens a shell or Claude Code
  session in a folder; a background session with a command, or any
  request that runs one, is refused with `requiresUser` (exit 6). termx
  would run it outside the sandbox and the permission prompts of the
  agent that asked. Only you start a command, in the window.
- **Typing without your approval.** There is no raw key path: every
  `termx session send` is shown to you and needs **Allow**, and is off
  unless you turned on **Allow typing into other sessions**
  (`mcp.allow_send`) in Settings.
- **Changing what tools may do.** `mcp.*`, `shell.*`, `editor.*`, `log.*`,
  `updates.*` and `version` are yours: refused to the command and the
  tools (exit 6), whatever the caller.
- **Being another session.** `self` and every check of who asks come from
  the processes; `TERMX_SESSION_ID` gets a program nothing more.
- **Reading other projects**, unless you allow every session.
- **Retitling a session you named.**
- **Installing a plugin silently.** `termx skill setup` and `remove`
  always ask you. Only user-level installs exist: none per project.
- **Driving termx from another machine, or scripting it** with a generic
  remote procedure call or an embedded language: termx listens only on a
  local socket of your user, with a secret it gives to the programs of its
  terminals.
