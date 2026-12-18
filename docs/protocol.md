# The termx socket protocol

termx listens on a local socket that the programs of its terminals talk
to: the hooks of its Claude Code plugin, the `termx` command and its MCP
server. This page is the reference of what they say. The types are in
`crates/termx-protocol` (`lib.rs` and `control.rs`). The command itself is
described in [The termx command](cli.md).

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
`sessionWait`, `sessionSend`, and in version 3 `sessionInspect`,
`eventsSubscribe` and `skillSetup`) do not take `caller` on trust. termx finds
the session the connecting process runs in: the one whose terminal
process is its nearest ancestor (at most 32 parents up; on Windows a
"parent" that started after its child is not one). Then:

- a `caller` that names another session is refused (`unauthorized`);
- a program termx cannot place (the system did not tell the process, or
  it runs in no session of termx) is **unverified**: it may not title,
  read, wait on or follow a session (`unauthorized`) and has no `self`;
  its sends and setups are shown to the user as from an "Unverified
  program", and all unverified programs share one rate limit;
- counts (titles, reads, waits, sends, event streams, setups) are kept
  per session found this way, so naming other sessions buys nothing.

`whoami` ignores `caller` altogether: it answers what termx found from the
process, and nothing else.

## Framing

One JSON object per line, `\n` after it; one response line per request, in
order, on the same connection. The one exception is `eventsSubscribe`,
which answers with several lines (see [Events](#events)). A request is at most 64 KiB, a response at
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
- `result`: what a version 2 or 3 operation answers.
- `event`: one event of `eventsSubscribe`, in a line of its own (version
  3).
- `error.details`: for `invalid`, the list of problems; for `rateLimited`,
  `{"retryAfterSeconds": n}`; for `unknownSession` and `ambiguous`, the
  sessions a target could mean (see [Targets](#targets)).

## Versions

termx speaks versions 1, 2 and 3. A new version only adds operations,
fields and error kinds; clients ignore fields they do not know.

- **Version 1**: `ping` and `hook`. The hook sender keeps sending version 1,
  so that it works with any termx, older or newer.
- **Version 2**: the configuration, themes, key bindings, sessions,
  `open` and `notify` (the table below, except the operations marked 3). A
  version 2 operation in a version 1 request is answered `unknownOp`. A
  termx that only speaks version 1 answers a version 2 request
  `unsupportedVersion`.
- **Version 3**: `whoami`, `sessionInspect`, `eventsSubscribe` (the only
  operation that streams), `skillSetup`, `exit` in `sessionWait` (and
  `exitCode` in its result), the error kind `ambiguous` and the
  `candidates` of a target that names no session or several. A version 3
  operation in a version 2 request is answered `unknownOp`, so a version 2
  client gets exactly what it always got.
- A client sends each request in the oldest version that has it, so that
  an older termx still answers what it knows. `sessionWait` with `exit` is
  only ever sent as version 3: a version 2 termx would ignore `exit` and
  wait for any change. A termx older than the request answers
  `unsupportedVersion`; `termx` then says that termx is older than the
  command.
- `ping` answers `protocol` (the newest version termx speaks) and
  `protocols` (all of them).

After `unauthorized`, `unsupportedVersion`, `tooLarge` or `malformed`,
termx closes the connection; after other errors the connection stays open.

## Operations

| `op`              | v   | Fields                                                                             | `result`                                                                |
| ----------------- | --- | ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| `ping`            | 1   |                                                                                    | in the response itself: `protocol`, `protocols`, `app`, `version`       |
| `hook`            | 1   | `session`, `event`                                                                 | none                                                                    |
| `configGet`       | 2   | `key?` (dotted key or table)                                                       | `{key?, value, setInFile, path, problems?}`                             |
| `configSchema`    | 2   |                                                                                    | `{schema}`: the JSON Schema of `config.toml`                            |
| `configSet`       | 2   | `patches: [{key, value?}]`, `dryRun?`                                              | `{diff: [{key, before, after}], warnings?, applied, path}`              |
| `configValidate`  | 2   | `text`                                                                             | `{valid, problems: [{key?, file?, line?, column?, message, severity}]}` |
| `themeList`       | 2   |                                                                                    | `{themes: [{name, appearance?, current}]}`                              |
| `themePreview`    | 2   | `name`, `seconds?` (default 20, at most 120)                                       | `{name, revertsInSeconds}`                                              |
| `themePreviewEnd` | 2   | `keep`                                                                             | a `configSet` result when kept, `{}` otherwise                          |
| `themeSet`        | 2   | `name`                                                                             | a `configSet` result                                                    |
| `keybindingList`  | 2   |                                                                                    | `{bindings: [{action, key, defaultKey?, description?}], reserved}`      |
| `keybindingSet`   | 2   | `action`, `key?` (absent: the default)                                             | a `configSet` result                                                    |
| `sessionList`     | 2   |                                                                                    | `{sessions: [SessionInfo]}`                                             |
| `sessionNew`      | 2   | `kind` (`claude`, `shell`, `background`), `cwd?`, `command?`, `name?`              | `{session: SessionInfo}`                                                |
| `open`            | 2   | `path`, `line?`, `column?`                                                         | `{displayPath, outside, line?}`                                         |
| `notify`          | 2   | `title`, `body?`                                                                   | `{}`                                                                    |
| `sessionRename`   | 2   | `title?` (absent or blank: remove it)                                              | `{session: SessionInfo}`                                                |
| `sessionRead`     | 2   | `session` (a target), `lines?` (default 50, at most 500)                           | `{session, screen, scrollback, scrollbackLines, cols, rows}`            |
| `sessionWait`     | 2   | `session` (a target), `state?`, `pattern?`, `timeoutSeconds?` (default 120, ≤ 600) | `{outcome, session?, matched?, waitedMs, exitCode?}`                    |
| `sessionWait`     | 3   | the same with `exit: true`, without `state` and `pattern`                          | the same                                                                |
| `sessionSend`     | 2   | `session` (a target), `text?`, `keys?: [name]`                                     | `{session: SessionInfo}`                                                |
| `whoami`          | 3   |                                                                                    | `Whoami`                                                                |
| `sessionInspect`  | 3   | `session` (a target)                                                               | `SessionInspected`                                                      |
| `eventsSubscribe` | 3   | `session?` (a target)                                                              | a stream: see [Events](#events)                                         |
| `skillStatus`     | 3   | none                                                                               | `{harnesses: [{id, detected, items: [{kind, path, state, message?}]}]}` |
| `skillSetup`      | 3   | `agent` (`claude`), `remove?`, `dryRun?`                                           | `{agent, action, applied, changes: [{path, description}]}`              |

A request that waits (`sessionWait`, `sessionSend`, `eventsSubscribe`,
`skillSetup`) ends as soon as its client closes the connection (`termx`
and the MCP server close it when the call is cancelled, on every
platform): the wait or the stream stops, and a send or a setup waiting for
the user is withdrawn from the window (a later Allow does nothing).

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

`Whoami` (version 3) is `{session, verified, project, folder,
termxVersion, protocols, socketReachable, settings: {allowSend,
readScope, autoTitle}}`. `session` (a `SessionInfo`), `project` and
`folder` are `null` when `verified` is false. `socketReachable` is always
true in an answer of termx; `termx whoami` sets it false when it could not
reach termx. `allowSend` is true only when `mcp.allow_send` is on and the
user confirmed it in the window; `readScope` is `project` or `all`.

`SessionInspected` (version 3) is a `SessionInfo` with three more fields:

- `agentState`: what its agent does, `{status, source, since,
waitingSince?, stale}`, or `null` when nothing reported it. `source` is
  `hooks` (of Claude Code) or `programStatus` (`OSC 7501`); `since` and
  `waitingSince` are in milliseconds since 1970; `stale` means termx can no
  longer vouch for it.
- `programStatus`: what its program last reported with `OSC 7501`, while
  that is what termx shows for it, `{state, kind?, progress?}`: `state`
  is `idle`, `working`, `blocked`, `done` or `error`; `kind` is
  `permission`, `question` or `auth` for `blocked`; `progress` is 0 to 100.
  Never the `title`, `msg` or `app` the program sent.
- `exitCode`: the status its program ended with, once it ended; absent
  when a signal ended it.

## Targets

`sessionRead`, `sessionWait`, `sessionSend`, `sessionInspect` and
`eventsSubscribe` name a session with a target, which termx resolves to
exactly one session before doing anything. The forms are in
`TARGET_FORMS` (`control.rs`):

| Target               | Names                                                                                                                                     |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| `s-0123456789abcdef` | the session with this identifier                                                                                                          |
| `89abcdef`           | the one session whose identifier ends with these hexadecimal digits (4 or more)                                                           |
| `Dev server`         | the one session whose name or task title is this, when no other session shows the same text, compared without case and surrounding blanks |
| `self`               | the session the asking process runs in, as termx finds it (see above)                                                                     |
| `focused`            | the session the focused pane shows                                                                                                        |

- `self` comes from the processes only, never from `caller` or
  `TERMX_SESSION_ID`: an unverified program has no `self`
  (`unknownSession`). `self` and `focused` are keywords, never titles.
- A title is compared whole: it is not a search. A name the user typed in
  the window counts, and so does a task title (`sessionRename`, or the
  `name` of `sessionNew`, which any program may give). Either counts only
  when no other session, in any project, shows the same text; otherwise
  the target is `ambiguous`. The title a program sets for its terminal
  (OSC 0 and 2) never counts.
- For `sessionRead`, `sessionWait`, `sessionInspect`, `sessionSend` and
  `eventsSubscribe`, a name or the end of an identifier is only looked for among the sessions of the
  reader's project, unless `mcp.read_scope = "all"` is confirmed. A full
  identifier, `self` and `focused` name a session whatever its project,
  and the scope is then checked (`requiresUser`; `sessionSend` keeps no
  scope for those). An unverified program names a session for
  `sessionSend` by its identifier only.
- A target that names no session is refused `unknownSession`, one that
  names several `ambiguous`. Both carry `details: {"candidates": [{id,
title, project}]}`, at most 20: the sessions it matches when it is
  ambiguous, otherwise every session it may name. Nothing is done.

Targets are resolved for requests of version 2 too: a version 2 client
that sends an identifier gets what it always got. It never sees
`ambiguous` unless it sends something else than an identifier, and then
treats the kind it does not know as a failure.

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
  Code; only the user starts a command, in the window. `name` becomes the
  task title of the session (as `sessionRename` gives), never a name of
  the user: a program cannot make a session that outranks another as a
  target.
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
  `state`, `changed`, `matched` (with the line in `matched`), `exited`
  (with `exitCode` in version 3, absent when a signal ended the program),
  `closed` (no `session` then) or `timedOut`. With `exit: true` (in
  version 3) it waits only for the program of the session to end, and
  returns at once when it has ended already; `exit` with a `state` or a
  `pattern` is `invalid`. Held to the same sessions as `sessionRead`. Sixteen waits at
  once, four per session; beyond that `rateLimited`.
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

- **`whoami`** (version 3) answers for any program with the ticket,
  verified or not; it is never refused for being unverified, it says so.
- **`sessionInspect`** (version 3) answers one session as `sessionList`
  would, with what its agent does, what its program last reported and
  how it ended: metadata only, never output, nor the title, message or
  name a program put in its `OSC 7501` report. Held to the rules of
  `sessionRead`: a verified program, and a session of its project unless
  the user allows every one.
- **`skillStatus`** (version 3) answers what of the termx plugin of each
  coding agent is installed, as the window sees it (its configuration of
  Claude Code), reading files only; `unavailable` from a termx without a
  window. `termx skill status` and `skill_status` ask it inside termx.
- **`skillSetup`** (version 3) installs or removes (`remove: true`) the
  termx plugin of a coding agent, with the code the window runs when the
  user sets the integration up there (`termx_claude`). `agent` is
  `claude` (`invalid` otherwise). `dryRun: true`, or a request that would
  change nothing, answers the changes with `applied: false` and asks
  nothing. Otherwise the window asks the user (`skill-setup-requested`:
  `{id, agent, action, callerId, callerTitle, callerKind, changes: [{path,
description}], timeoutMs}`; `callerId` and `callerKind` are the session
  termx found, shown next to its title, which a program may have set), without blocking anything, and the
  answer comes back through the command `skill_setup_answer` (`{id,
allow}`); `skill-setup-ended` (`{id}`) withdraws the prompt. A no, no
  answer within 120 seconds (`SKILL_CONFIRM_SECONDS`), or the client going
  away, is `denied` and changes nothing; a termx without its window
  answers `unavailable`. One setup waits for the user at a time (another
  is `rateLimited`), and each session (all unverified programs together)
  may ask two at once, then one every 30 seconds (`rateLimited`). An
  unverified program may not ask (`unauthorized`; a dry run is answered).
  After a yes, what would change is looked at again: when it is not what
  the user was shown, nothing is done (`internal`). The answer lists what
  was changed. Every request is logged: who asked,
  which agent, which action, and the answer.

Operations on the configuration answer `unavailable` in a build of termx
without a configuration file.

## Events

`eventsSubscribe` (version 3) is the only operation that answers with
more than one line. On success:

1. a first response, `result` being `{project, session?}`: the project
   whose sessions are followed (`null` when every session is, with
   `mcp.read_scope = "all"`), and the one session followed when a
   `session` target was given;
2. one line per event, as it happens:

   ```text
   {"v":3,"ok":true,"event":{"type":"agent_state_changed","at":1765000000000,"session":"s-0123456789abcdef","payload":{"state":"done","agentId":"claude-code"}}}
   ```

3. when termx ends the stream, a last response with `result: {ended}`:
   `sessionClosed` (the one session followed was closed), `scopeChanged`
   (it may no longer be read), `quitting`
   (termx quits) or `tooSlow` (the client did not read its lines; 256 may
   wait to be written). A stream otherwise lasts until the client closes
   the connection, which ends it with no last line.

A refusal comes instead of the first response, as for any operation.

| `type`                   | `payload`                                                                                                                                        |
| ------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `session_created`        | `{kind, agentId}`: `claude`, `shell` or `background`, and the coding agent (`SessionInfo.agentId`)                                               |
| `session_closed`         | `{}`                                                                                                                                             |
| `session_exited`         | `{exitCode}`, `null` when a signal ended it                                                                                                      |
| `agent_state_changed`    | `{state, agentId}`: as `SessionInfo.agent` and `SessionInfo.agentId` name them, `null` when there is none; also sent when only `agentId` changes |
| `program_status_changed` | `{state, kind, progress}` as in `programStatus`, all `null` when cleared                                                                         |
| `title_changed`          | `{source}`: `user` (its name) or `task` (its task title); never a title                                                                          |
| `focus_changed`          | `{}`; `session` is the newly focused session, or `null`                                                                                          |

`at` is when termx saw it, in milliseconds since 1970. The list of types
is `EVENT_TYPES` (`control.rs`); a client ignores a type it does not know.
Events are metadata only: never output, a title or message a program
chose, the clipboard, a link or a path.

- Only a verified program may follow events (`unauthorized` otherwise),
  and only the sessions started in its project unless the user allowed
  every session (`mcp.read_scope = "all"`, confirmed in the window, looked
  at again on every change). A `session` target is held to the same scope
  as `sessionRead`. `focus_changed` names a session the stream may not
  follow as `null`; a stream of one session hears only when that session
  gains or loses the focus.
- At most 8 streams at once in all, every session and project together
  (`MAX_EVENT_STREAMS`), 2 per session
  (`MAX_EVENT_STREAMS_PER_CALLER`); beyond that `rateLimited`.

## Error kinds

`malformed`, `tooLarge`, `unsupportedVersion`, `unauthorized`, `unknownOp`,
`unknownSession`, `internal`, in version 2 `invalid`, `notFound`,
`rateLimited`, `unavailable`, `requiresUser`, `denied` (the user said no,
or did not answer in time), and in version 3 `ambiguous` (a target that
names several sessions). `unknownSession` and `ambiguous` for a target
carry `details.candidates` (see [Targets](#targets)). A kind a client does
not know is to be treated as a failure. `unauthorized` from an operation
(`sessionRename` from a program that does not run in the session) leaves
the connection open.

The exit statuses `termx` gives each kind are listed in
[The termx command](cli.md#exit-status).
