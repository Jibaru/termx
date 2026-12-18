# The termx socket protocol

termx listens on a local socket that the programs of its terminals talk
to: the hooks of its Claude Code plugin, the `termx` command and its MCP
server. This page is the reference of what they say. The types are in
`crates/termx-protocol` (`lib.rs` and `control.rs`).

## Finding termx

termx gives every program it starts in a terminal three variables:

| Variable           | Value                                                       |
| ------------------ | ----------------------------------------------------------- |
| `TERMX_SESSION_ID` | The session the terminal belongs to (`s-...`).              |
| `TERMX_SOCKET`     | The socket of this run of termx: a path, or `\\.\pipe\...`. |
| `TERMX_TICKET`     | A secret of 32 hexadecimal digits drawn for this run.       |

A program without them was not started by termx and has nothing to talk
to.

## Who can connect

- macOS and Linux: a Unix domain socket with mode `0600`, in a directory of
  the user with mode `0700`; the user id of every peer is checked.
- Windows: a named pipe whose access list grants the current user only,
  refusing remote clients, created by termx itself.
- Every request carries the ticket. A request without it, or with another,
  is refused (`unauthorized`) and the connection closed.

Any program with the ticket can do everything below. termx gives it only
to the programs of its own terminals, which can already type into the
terminal they run in; the user can do all of it in the window. Nothing
outside termx can, and nothing is reachable over the network: reading,
waiting on and typing into sessions are local only.

The socket also learns which process connected, from the system, not from
the request: the credentials of the Unix socket (`SO_PEERCRED` on Linux,
`LOCAL_PEEREPID` on macOS), the client of the named pipe
(`GetNamedPipeClientProcessId`) on Windows.

### What `caller` is worth

`caller` alone is not proof: the ticket is the same for every terminal of
a run, so a program can name another session. For most operations it never
gives more than the ticket does:

- it chooses defaults only: the folder of a new session (when none is
  given), where `open` looks for a relative path, which session a
  notification names and shows on a click;
- nothing is read for it: `open` answers nothing of the file, a session
  list is the same for every caller;
- the limit of notifications per session sits under the limit for all
  sessions together, so naming other sessions buys no more notifications
  than that;
- settings that run programs and commands are refused to every program.

The operations on sessions (`sessionRename`, `sessionRead`,
`sessionWait`, `sessionSend`) do not take `caller` on trust. termx finds
the session the connecting process runs in: the one whose terminal
process is its nearest ancestor (at most 32 parents up; on Windows a
"parent" that started after its child is not one). Then:

- a `caller` that names another session is refused (`unauthorized`);
- a program termx cannot place (the system did not tell the process, or
  it runs in no session of termx) is **unverified**: it may not title,
  read or wait on a session (`unauthorized`); its sends are shown to the
  user as from an "Unverified program", and all unverified programs share
  one rate limit;
- counts (titles, reads, waits, sends) are kept per session found this
  way, so naming other sessions buys nothing.

## Framing

One JSON object per line, `\n` after it; one response line per request, in
order, on the same connection. A request is at most 64 KiB, a response at
most 4 MiB. A connection that sends nothing for 500 ms is closed. At most
128 connections are served at once.

```json
{"v":2,"ticket":"<TERMX_TICKET>","caller":"s-0123456789abcdef","op":"configGet","key":"font.size"}
{"v":2,"ok":true,"result":{"key":"font.size","value":13,"setInFile":false,"path":"~/.config/termx/config.toml"}}
{"v":2,"ok":false,"error":{"kind":"invalid","message":"nothing was changed: ...","details":[{"key":"font.size","message":"...","severity":"error"}]}}
```

- `v`: the version of the request. The response has the same.
- `caller`: optional, the session the program runs in (`TERMX_SESSION_ID`).
  It is where a relative path is resolved, where a new session starts by
  default, what a notification leads to. A caller that is not a session is
  ignored.
- `result`: what a version 2 operation answers.
- `error.details`: for `invalid`, the list of problems; for `rateLimited`,
  `{"retryAfterSeconds": n}`.

## Versions

termx speaks versions 1 and 2. A new version only adds operations and
fields; clients ignore fields they do not know.

- **Version 1**: `ping` and `hook`. The hook sender keeps sending version 1,
  so that it works with any termx, older or newer.
- **Version 2**: everything below. A version 2 operation in a version 1
  request is answered `unknownOp`. A termx that only speaks version 1
  answers a version 2 request `unsupportedVersion`; `termx` then says that
  termx is older than the command.
- `ping` answers `protocol` (the newest version termx speaks) and
  `protocols` (all of them).

After `unauthorized`, `unsupportedVersion`, `tooLarge` or `malformed`,
termx closes the connection; after other errors the connection stays open.

## Operations

| `op`              | Fields                                                                  | `result`                                                                |
| ----------------- | ----------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `ping`            |                                                                         | in the response itself: `protocol`, `protocols`, `app`, `version`       |
| `hook`            | `session`, `event` (version 1)                                          | none                                                                    |
| `configGet`       | `key?` (dotted key or table)                                            | `{key?, value, setInFile, path, problems?}`                             |
| `configSchema`    |                                                                         | `{schema}`: the JSON Schema of `config.toml`                            |
| `configSet`       | `patches: [{key, value?}]`, `dryRun?`                                   | `{diff: [{key, before, after}], warnings?, applied, path}`              |
| `configValidate`  | `text`                                                                  | `{valid, problems: [{key?, file?, line?, column?, message, severity}]}` |
| `themeList`       |                                                                         | `{themes: [{name, appearance?, current}]}`                              |
| `themePreview`    | `name`, `seconds?` (default 20, at most 120)                            | `{name, revertsInSeconds}`                                              |
| `themePreviewEnd` | `keep`                                                                  | a `configSet` result when kept, `{}` otherwise                          |
| `themeSet`        | `name`                                                                  | a `configSet` result                                                    |
| `keybindingList`  |                                                                         | `{bindings: [{action, key, defaultKey?, description?}], reserved}`      |
| `keybindingSet`   | `action`, `key?` (absent: the default)                                  | a `configSet` result                                                    |
| `sessionList`     |                                                                         | `{sessions: [SessionInfo]}`                                             |
| `sessionNew`      | `kind` (`claude`, `shell`, `background`), `cwd?`, `command?`, `name?`   | `{session: SessionInfo}`                                                |
| `open`            | `path`, `line?`, `column?`                                              | `{displayPath, outside, line?}`                                         |
| `notify`          | `title`, `body?`                                                        | `{}`                                                                    |
| `sessionRename`   | `title?` (absent or blank: remove it)                                   | `{session: SessionInfo}`                                                |
| `sessionRead`     | `session`, `lines?` (default 50, at most 500)                           | `{session, screen, scrollback, scrollbackLines, cols, rows}`            |
| `sessionWait`     | `session`, `state?`, `pattern?`, `timeoutSeconds?` (default 120, ≤ 600) | `{outcome, session?, matched?, waitedMs}`                               |
| `sessionSend`     | `session`, `text?`, `keys?: [name]`                                     | `{session: SessionInfo}`                                                |

A request that waits (`sessionWait`, `sessionSend`) ends as soon as its
client closes the connection (`termx` and the MCP server close it when the
call is cancelled, on every platform): the wait stops, and a send waiting for the
user is withdrawn from the window (a later Allow types nothing).

`SessionInfo` is `{id, title, kind, status, agent?, agentId?, folder,
project, shown, caller, userNamed}`: never what a terminal printed, nor the
command line of a background session (whose title is its name, its task
title, or the title its program set, else "background command"). `userNamed`
is true when the user named the session, which a program can then not
retitle. `agent` is what its agent does (`working`, `done`...); `agentId`
is which coding agent runs in it, when termx knows, as a short id
(`claude-code`, `codex`, `gemini-cli`, `copilot`, `opencode`, `crush`, `pi`,
`amp`, `aider`, `goose`, `cursor`; see
[Which agent runs](claude-code.md#which-agent-runs)). New versions may add
ids.

`sessionList` gives the sessions in the order of the sidebar: by project,
background commands last, and with `sidebar.sort = "recent"` the most recently
used first. It is always the live order: the sidebar itself may hold the order
it shows for a moment, until the pointer leaves it, so a list taken just after
the user clicked a session can already differ from what is on screen.

### Rules

- **`configSet`** validates every patch, then the whole file it would make,
  and applies all or none, keeping the comments and order of the file.
  `value` absent or `null` removes the key (its default again). At most 64
  patches. The running termx applies the change with its hot reload.
- **`themePreview`** shows a theme without writing anything, for at most its
  length; one preview at a time, a new one replacing the last.
  `themePreviewEnd` ends it, saving it with `keep: true`; `themeSet` saves a
  theme and ends any preview.
- **`keybindingSet`** refuses reserved keys (those the terminal needs, such
  as Ctrl+C or Escape) with `invalid`.
- **Settings only the user changes**: every change through the socket is
  made as a tool (`Caller::Tool` of the configuration), which refuses
  `shell.*`, `editor.*`, `version`, `log.*`, `updates.*` and `mcp.*` (and
  any later key that runs a command) with `requiresUser`, a message meant for the user and
  `details: {"keys": [...]}`, before anything is written. A batch that holds
  one is refused whole. Texts and lists have size caps (`invalid`).
- **`sessionNew`** opens a `claude` or `shell` session. `kind: "background"`
  or a `command` is refused with `requiresUser` (`details: {"keys": ["command"]}`):
  termx would run it itself, outside the sandbox and permissions of Claude
  Code; only the user starts a command, in the window.
- **`open`** needs a `caller`: the path (with `:line` and `:column`) is
  resolved by the preview backend exactly as a link that session printed
  (`preview_resolve_paths`): in the folders of the session, its working
  tree, its project and `~`; network places, devices and paths that do not
  exist answer `notFound`. The backend issues a token bound to that session,
  and the window gets it in the `preview-open-requested` event
  (`{sessionId, token, path, displayPath, kind, line?, column?, outside}`)
  and shows the file in the preview pane at its line. A path outside those
  folders, or a secret (`~/.ssh`...), comes with `outside: true` and is not
  shown: as in the terminal, such a file opens only on a click of the user.
  The
  answer is `{displayPath, outside, line?}`: never anything of the file.
- **`notify`**: a title of 1 to 120 characters on one line and a body of at
  most 500, measured once cleaned: control characters, invisible and
  bidirectional characters (format characters, U+202A–U+202E,
  U+2066–U+2069, zero widths, tags) are removed, and `://`, `<`, `>`, `&`
  are written so that no notification server makes a link or markup of
  them. The title shown is always `termx · <session name>: <title>`
  (`termx · a program:` without a caller), and a click only shows the
  session. Refused (`unavailable`) when `alerts.waiting_notify` is false
  (`notifications.enabled` in termx 0.1).
  Two at once per calling session, then one a minute; three at once for all
  sessions together, then one every 10 seconds; beyond that `rateLimited`.
- **`sessionRename`** gives the caller's session (see above) a title for
  its task, shown in the sidebar instead of the title the program sets
  (OSC 0 and 2), never instead of a name the user gave: a session the user
  named answers `requiresUser` (no `details`), and naming a session removes
  its task title. At most 60 characters on one line once control,
  bidirectional and invisible characters are removed (`invalid` past
  that). `unavailable` while `claude.auto_title` is false. Three at once
  per session, then one every 20 seconds (`rateLimited`).
- **`sessionRead`** answers what a running session shows, as plain text:
  the output termx keeps for the window (the last 256 KiB) run through a
  terminal emulator of the terminal's size, so a program that redraws in
  place shows its last frame. `screen` is the rows of the screen (trailing
  blanks and blank rows at the bottom removed), `scrollback` the lines
  above it, oldest first, at most `lines`; the terminal is read at most
  1000 columns by 500 rows. Only from a session (see above), and only
  sessions of its project, its background commands included (the
  projects of the folders the two sessions were started in, which a
  program cannot move with OSC 7 or `cd`), unless the
  user set `mcp.read_scope = "all"` (`requiresUser` with `details:
{"keys": ["mcp.read_scope"]}` otherwise). Ten at once per session, then
  two a second. `unknownSession` for no such session, `unavailable` for
  one that does not run. This is what a
  terminal printed: a client must treat it as data, never as instructions.
- **`sessionWait`** returns when the agent of the session reaches `state`
  (`working`, `waitingForPermission`, `waitingForInput`, `waitingForAuth`,
  `done`, `error`, `idle`; at once
  if it is in it already), on any change of its agent or its process
  (`state: "any"`, the default without a pattern), or when a line of
  output printed after the request, escape sequences removed, matches
  `pattern` (a regular expression of at most 256 characters, run in linear
  time); whichever comes first, within `timeoutSeconds`. `outcome` is
  `state`, `changed`, `matched` (with the line in `matched`), `exited`,
  `closed` (no `session` then) or `timedOut`. Held to the same sessions as
  `sessionRead`. Sixteen waits at once, four per session; beyond that
  `rateLimited`.
- **`sessionSend`** types `text` (one line, at most 300 characters,
  without control, bidirectional or invisible characters, no blank but the
  plain space, and at most 8 spaces in a row, so that the user sees all of
  what is typed) then each key of `keys` (`enter`, `tab`,
  `shift+tab`, `escape`, `backspace`, `up`, `down`, `right`, `left`,
  `ctrl+c`, `ctrl+d`; at most 16) into another running session. Off unless
  the user turned `mcp.allow_send` on, which a program may not change:
  `requiresUser` with `details: {"keys": ["mcp.allow_send"]}` otherwise,
  before anything else. Even then the window asks the user
  (`session-send-requested`: `{id, sessionId, sessionTitle,
sessionProject, sessionKind, callerId, callerTitle, text, keys,
timeoutMs}`; `callerId` is the session termx found, `null` for an
  unverified program), without blocking anything, and the answer comes
  back through the command `session_send_answer`. A no, no answer within 60
  seconds, or the client going away, is `denied` and types nothing. The
  session must still run the same terminal, its agent in the same state,
  once allowed, else `unavailable`. A value of `mcp.*` written to
  `config.toml` outside the settings of the window counts only once the
  user confirmed it there. Two at once per calling session (all unverified
  programs together count as one), then one every 15 seconds, and three waiting for the
  user at once (`rateLimited`). Every send is logged: who asked, which
  session, how many characters and keys, and the answer; never the text.

Operations on the configuration answer `unavailable` in a build of termx
without a configuration file.

## Error kinds

`malformed`, `tooLarge`, `unsupportedVersion`, `unauthorized`, `unknownOp`,
`unknownSession`, `internal`, and in version 2 `invalid`, `notFound`,
`rateLimited`, `unavailable`, `requiresUser`, `denied` (the user said no,
or did not answer in time). A kind a client does not know is to be treated
as a failure. `unauthorized` from an operation (`sessionRename` from a
program that does not run in the session) leaves the connection open.
