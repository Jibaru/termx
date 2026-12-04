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
outside termx can, and nothing is reachable over the network.

### What `caller` is worth

`caller` is not checked against the program that sends it: the ticket is
the same for every terminal of a run, so a program can name another
session. It never gives more than the ticket does:

- it chooses defaults only: the folder of a new session (when none is
  given), where `open` looks for a relative path, which session a
  notification names and shows on a click;
- nothing is read for it: `open` answers nothing of the file, a session
  list is the same for every caller;
- the limit of notifications per session sits under the limit for all
  sessions together, so naming other sessions buys no more notifications
  than that;
- no operation is allowed or refused because of the caller: settings that
  run programs and commands are refused to every program.

Binding it (a ticket per session, or the session found from the process
that connects) is possible later without changing the protocol.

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

| `op`              | Fields                                                                | `result`                                                                |
| ----------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `ping`            |                                                                       | in the response itself: `protocol`, `protocols`, `app`, `version`       |
| `hook`            | `session`, `event` (version 1)                                        | none                                                                    |
| `configGet`       | `key?` (dotted key or table)                                          | `{key?, value, setInFile, path, problems?}`                             |
| `configSchema`    |                                                                       | `{schema}`: the JSON Schema of `config.toml`                            |
| `configSet`       | `patches: [{key, value?}]`, `dryRun?`                                 | `{diff: [{key, before, after}], warnings?, applied, path}`              |
| `configValidate`  | `text`                                                                | `{valid, problems: [{key?, file?, line?, column?, message, severity}]}` |
| `themeList`       |                                                                       | `{themes: [{name, appearance?, current}]}`                              |
| `themePreview`    | `name`, `seconds?` (default 20, at most 120)                          | `{name, revertsInSeconds}`                                              |
| `themePreviewEnd` | `keep`                                                                | a `configSet` result when kept, `{}` otherwise                          |
| `themeSet`        | `name`                                                                | a `configSet` result                                                    |
| `keybindingList`  |                                                                       | `{bindings: [{action, key, defaultKey?, description?}], reserved}`      |
| `keybindingSet`   | `action`, `key?` (absent: the default)                                | a `configSet` result                                                    |
| `sessionList`     |                                                                       | `{sessions: [SessionInfo]}`                                             |
| `sessionNew`      | `kind` (`claude`, `shell`, `background`), `cwd?`, `command?`, `name?` | `{session: SessionInfo}`                                                |
| `open`            | `path`, `line?`, `column?`                                            | `{displayPath, outside, line?}`                                         |
| `notify`          | `title`, `body?`                                                      | `{}`                                                                    |

`SessionInfo` is `{id, title, kind, status, agent?, folder, project, shown,
caller}`: never what a terminal printed, nor the command line of a
background session (whose title is its name, or the title its program set,
else "background command").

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
  `shell.*`, `editor.*`, `version` and `log.*` (and any later key that runs
  a command) with `requiresUser`, a message meant for the user and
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

Operations on the configuration answer `unavailable` in a build of termx
without a configuration file.

## Error kinds

`malformed`, `tooLarge`, `unsupportedVersion`, `unauthorized`, `unknownOp`,
`unknownSession`, `internal`, and in version 2 `invalid`, `notFound`,
`rateLimited`, `unavailable`, `requiresUser`. A kind a client does not know is to be
treated as a failure.
