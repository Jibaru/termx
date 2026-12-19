# Changelog

All notable changes to termx are documented in this file. It is generated
from the change files in `.changeset/` when a release is cut, so do not edit
it by hand. See [CONTRIBUTING.md](CONTRIBUTING.md#changelog-and-commits).

## 0.4.0 (2026-12-19)

### Features

#### The termx command for coding agents: who am I, inspect, wait for the exit, events

The `termx` command, and the MCP tools of the Claude Code plugin, let a
coding agent work with the other sessions of termx more safely:

- **`termx whoami`** (tool `whoami`) says which session the program runs in,
  as termx finds it from its processes (never from `TERMX_SESSION_ID`), and
  what you allow tools to do.
- **Sessions by name.** Every command that acts on a session takes its
  identifier, the end of it (4 or more hexadecimal digits), its name or task title,
  `self` or `focused`. A name that matches no session, or several, does
  nothing and lists the sessions it could mean.
- **`termx session inspect`** (tool `inspect_session`) shows what a session
  runs, what its agent does, what its program last reported and how it
  ended, without reading anything it printed.
- **`termx session wait --exit`** (`exit` in `wait_for_session`) waits for
  the program of a session to end, and exits with its status.
- **`termx events`** prints a line each time a session of the project is
  created, closed or exits, its agent changes state, it is retitled, or the
  focus moves: metadata only, never output.
- **`termx guide`** prints the guide for coding agents; the skills of the
  plugin are made from it, so they always match the command.
- **`termx skill status`** (tool `skill_status`) says what of the Claude Code
  plugin is installed and whether it is current, part by part.
  **`termx skill setup`** and **`termx skill remove`** install or remove it,
  always after asking you: in the termx window, or on the terminal outside
  termx. There is no option to skip the question.
- Exit statuses are documented in `termx --help`: 7 when a name matches no
  session or several, 8 when you said no, 130 when interrupted.

Nothing here runs a command or types into a session without your Allow. See
`docs/cli.md`.

### Fixes

#### Keep macOS permissions across updates

macOS forgot the permissions you gave termx, such as the microphone for the
programs run in it, every time termx updated, and asked again or refused:
each release was signed in a way that made it a new app to macOS. Releases
are now all signed with the same certificate, so macOS recognises every
update as the same termx. You may be asked once more after the first update
signed this way; after that, your permissions stay. macOS still warns the
first time you open a downloaded termx, as before.

## 0.3.2 (2026-12-18)

### Features

#### See which coding agent runs in each session

Each row of the sidebar names the coding agent that runs in it, in small
text at the end of its title: Claude Code, Codex, Gemini CLI, Copilot,
OpenCode, Crush, Pi, Amp, Aider, Goose or Cursor. The name is also first in
the subtitle of the toolbar, on the second line of the activity inbox and in
the list of the attention island. termx knows it from the hooks of Claude
Code, from what a program says of itself (`OSC 7501`), and on macOS and Linux
from the program in the foreground of a shell session; it never guesses, and
a shell where no agent runs shows nothing. `sidebar.agent` turns it off.
`termx session list` and the `list_sessions` tool say it too (`agentId`).
Settings has an About page, which says that termx is independent of the
makers of these agents.

#### Sort the sidebar by recent use

The sidebar can now put the sessions you used last first: **Sort: Recently
Used** in the menu at the bottom of the sidebar, in the command palette, or
`sidebar.sort = "recent"` in `config.toml`. Sessions are sorted within their
project, and the projects by their most recent session; background commands
stay last. Only what you do counts as a use (showing a session, focusing it,
typing in it), never what its agent or program does, and it is remembered
across restarts.

Rows move with a short spring, and only once the pointer has left the sidebar
and you are done going through it with the keyboard, so nothing moves under
the pointer. With reduced motion they simply are in their new place. The hints
and shortcuts Cmd+1 to Cmd+9 always count the rows as shown.

Dragging a session while the sidebar sorts by recent use keeps the order you
see as your own and switches back to manual sorting, with a toast that offers
to undo it. Programs that list the sessions (`list_sessions`) get them in the
order of the sidebar.

### Fixes

#### Let programs in termx use the microphone on macOS

Voice input in a program run in termx, such as Claude Code's "hold Space to
talk", could not record on macOS: it reported that there was no recording
device. macOS counts the microphone use of a program in a terminal as the
terminal's own, and termx did not declare that programs in it may ask for
the microphone, so macOS refused without asking. termx now declares it, and
the first time a program asks, macOS asks you whether termx may use the
microphone. termx itself records nothing.

After updating, quit termx and open it again, then start voice input: allow
termx when macOS asks. If you said no, turn termx on in System Settings ›
Privacy & Security › Microphone.

## 0.3.1 (2026-12-11)

### Features

#### A new app icon

termx has a new icon in the Graphite style: a prompt and its blue cursor
under the attention island, on a graphite tile. It is simplified at the
smallest sizes, so it stays readable in the menu bar, Finder lists and the
Windows taskbar. On macOS 26 it is a Liquid Glass icon that follows the
light, dark, clear and tinted appearances.

## 0.3.0 (2026-12-11)

### Features

#### Floating panels, a System Settings window, and macOS menus and alerts

Everything that opens over the window takes the Graphite design:

- **Command palette and activity.** Floating panels, as Spotlight: a large
  search field, the results in groups under small headers (commands and
  sessions; what needs you, what failed, what is done, what works), the
  selection a blue pill, the key of each command, and of each of the first
  nine sessions, at the end of its row, and a bar at the bottom with the
  keys of the actions ("↵ Run · ⌘↵ Change Shortcut · esc Close"). The
  activity can now be searched: type a few words of the title, the project or
  the message of a session.
- **Settings.** A window in the manner of System Settings: the sections in a
  list with a glyph each, a search above them that finds any option, and on
  the right the options in rounded groups, each with its control: a switch, a
  pop-up button, a segmented control for two or three choices, a field with a
  stepper for numbers.
- **Alerts.** A concise title and text, the buttons at the bottom right, the
  default one blue and a destructive one red.
- **Menus.** Rows highlighted in blue under the pointer, the shortcuts on the
  right, separators between groups and before Close.
- **Toasts and the hover card.** The undo toast is a capsule at the bottom,
  and the card shown over a path shares the material of the menus.
- **Focus.** The focus ring is a soft blue halo, as in macOS, visible at 3:1
  or more on every surface.

#### A source-list sidebar, a unified toolbar and the attention island

The window takes the Graphite design:

- **Sidebar.** One line per session, with its glyph and its title. A session
  that needs you, or that failed, grows a second line that says why in
  termx's words ("Wants to run `pnpm test auth` · now", "Exited with code 1 ·
  25m"). The branch, the worktree and the last activity are in the tooltip and
  the header of the pane. Project headers are small and collapsible, and a
  collapsed project counts the sessions that need you. The selection is a
  rounded pill that turns grey while another window has the focus. **New
  Session** is at the bottom. Hold <kbd>Cmd</kbd> (<kbd>Ctrl</kbd> elsewhere)
  to see the key of each of the first nine sessions.
- **Toolbar.** Above the terminals: the title of the focused session with its
  project and branch, a "+" pull-down to start sessions, the layout as a
  segmented control (one pane, split right, split down), the preview pane and
  the activity.
- **Attention island.** The "Needs you" box is gone: the toolbar names the
  session that has waited longest and what it wants, with a count of the
  others. Click it for the list of all of them, where a permission prompt of
  Claude Code can be answered with **Allow**, **Always Allow…** or **Deny**.
  termx reads the prompt from the screen of the session and types the key of
  the option you chose, only if the prompt is still the one shown; see
  `docs/claude-code.md`.

#### One glyph per session says what it is doing

Each session in the sidebar and in the header of its pane now leads with one
glyph that carries its whole state, in place of the coloured chips
("Working", "Needs permission · 3m") and the "Running" on every row:

- **Working**: a dotted circle with a sweep that turns. When the program
  reports a progress (`OSC 9;4`, or the `progress` of `OSC 7501`), a progress
  ring that fills instead.
- **Done**: a filled check, in the accent colour, until you look at the
  session; then a grey check.
- **Needs permission**: a filled triangle with an exclamation mark.
- **Waiting for input**: a speech bubble with a question mark.
- **Needs sign-in**: a padlock.
- **Error, failed, or exited with an error**: a red octagon with a cross.
- **Idle**: nothing for Claude Code; a shell shows a terminal and a
  background command its arrows, both grey.

Each state has a shape of its own, so it reads without its colour, and its
name and how long it has been so are in the tooltip and read by screen
readers. A change of state cross-fades in a fifth of a second; with reduced
motion the glyphs keep still. A session whose process does not run still
says so in words ("Exited with code 1", "Not running").

The Claude Code spark is gone from the rows: a Claude Code session is drawn as
a window with a prompt and a sparkle where a kind is shown. The icons of the toolbar,
the footer and the menus are redrawn with one stroke weight and one corner
radius, in the manner of SF Symbols.

#### A calmer look: graphite colours, the system font and fewer lines

The window is now neutral graphite with a single accent, blue. Amber means a
session needs you and red that something failed; nothing else in the window
is coloured, and the colours of the terminal are left to what programs print.
Running, working and done now share the accent blue (the `success` and `info`
roles), while diffs stay green and red.
The built-in termx-dark and termx-light themes have the new colours; your own
themes keep working, and every colour they leave out comes from the new
built-in theme of the same appearance.

The window uses the font of the system on macOS (SF Pro) and Inter, which
termx now bundles, on Windows and Linux. Monospace is kept for paths,
branches, commands and code; times and counts use tabular figures. The
terminal uses SF Mono on macOS and the bundled JetBrains Mono on Windows and
Linux when `font.family` is empty, which is now its default. A font you set
in `font.family` still comes first. The default used to be MesloLGS NF: if
your prompt is drawn for it (Powerlevel10k and the like), set
`font.family = "MesloLGS NF"` to keep the old look.

Areas are told apart by their surfaces rather than by borders, and spacing,
corners, text sizes and the speed of transitions follow one scale. With
"reduce motion" turned on in the system, nothing moves.

#### A window that looks like the system's: the sidebar material on macOS, Mica on Windows 11

On macOS the window has no title bar strip any more: the traffic lights sit in
the top of the sidebar, and the sidebar shows the sidebar material of macOS
behind it, as in Finder and Mail. It turns grey while another window is active,
and so does the selected session. The strip above the terminals and the top of
the sidebar move the window; a double click there zooms, minimises or does
nothing, as **Desktop & Dock** says. **Reduce transparency** and **Increase
contrast** turn the material off, at once.

On Windows 11 the window has Mica behind it, and keeps the title bar of
Windows with its caption buttons and snap layouts. Windows 10 and Linux stay
opaque, as before. The terminals are always painted on an opaque plane, on
every platform.

The window now takes the appearance of the theme, light or dark, and follows
the system with `theme = "system"`.

The window appears only once it is painted, in the colours of its theme,
with no flash of another colour at launch. In full screen on macOS, the room
for the traffic lights goes away.

See
[Window appearance](https://github.com/Jibaru/termx/blob/main/docs/window-appearance.md).

#### Undo closing a session, go back and forward between sessions, and a command palette

Closing a session shows a toast, **Session closed — Undo**. For a minute,
**Undo** or Option+Cmd+T (Ctrl+Shift+Z on Windows and Linux) reopens the
sessions closed last, up to ten, one at a time: each comes back to its place in
the sidebar with its name, folder and kind. The process still ends when you
close a session. Claude Code and a shell start again at once, under the rules
of a restored session: Claude Code carries on with its conversation and
replays only its safe launch flags, a shell starts in the same folder. A
background command comes back waiting for Enter, as after a restart.

Cmd+[ and Cmd+] (Alt+Shift+Left and Alt+Shift+Right on Windows and Linux) go
back and forward through the sessions you focused, like a browser, skipping
those closed since. Alt+Left, Alt+Right and Ctrl+- are left to the terminal:
shells and Claude Code use them.

Shift+Cmd+P (Ctrl+Shift+P) opens a command palette: type a few letters to find any
command, shown with its shortcut, or any session to go to it. On a command,
Cmd+Enter (Ctrl+Enter) records a new shortcut for it; if another command has
that shortcut, choose **Swap** or **Cancel**. The change is written to
`config.toml` like the settings write it and applies at once.

Cmd+K (Ctrl+Shift+K on Windows and Linux) clears the screen and the
scrollback of the terminal, as in Terminal.app, iTerm2 and Konsole.

**Show or hide the preview moves** to Option+Cmd+P (Ctrl+Shift+Y on Windows and
Linux): its old chord opens the palette. A `config.toml` that already gives one
of the new default chords to another action stays valid: its chord wins, and
the new action is left without a key, with a warning.

The new shortcuts can be changed in `[keybindings]` (`reopen_closed_session`,
`focus_back`, `focus_forward`, `open_command_palette`, `clear_scrollback`), in
the settings and from the palette itself.

### Fixes

#### A change that could not be saved is no longer shown as saved

When saving the workspace failed (a full disk, a folder that cannot be
written), a save that had started just before could finish last and mark the
workspace as saved again, although the latest change was not on disk. Saves
now run one at a time, so the state shown is always that of the latest save.

## 0.2.0 (2026-12-04)

### Features

#### An activity inbox, a filter for the sidebar, and alerts per status

**Activity** (Shift+Cmd+I, Ctrl+Shift+L on Windows and Linux) lists in one
place the sessions that wait for you (a permission or a sign-in first), those
that failed, those done that you have not seen, and those that report their
progress, with the project, the state, the message and how long. The arrows
or Tab move, Enter opens the session and marks it seen, Escape closes; it
updates while open.

Cmd+. (Ctrl+Shift+.) filters the sidebar: the sessions that wait, then those
that work, then those done or failed, then all again. A chip at the top of
the sidebar says which and how many; a click on it shows everything. Both
shortcuts can be changed in `[keybindings]`.

Each status (waiting, done, error) now chooses what it sets off in the new
`[alerts]` section, or **Settings › Alerts**: a notification, a count on the
badge of the app icon, a short built-in sound (with `sound_volume`), or any
mix. By default a wait and an error notify and count, a finished session only
counts, and nothing plays a sound. The badge counts the waits and what is done
or failed and not seen yet, and now shows on Windows too, as an overlay on the
taskbar button. `notifications.enabled` and `notifications.on_done` still
work, read as the new keys with a deprecation warning.

If you never changed the notification settings, two defaults change: a
session that fails now sends a notification, and a finished session you have
not seen now counts on the badge. Turn them off in **Settings › Alerts**
(`alerts.error_notify`, `alerts.done_badge`). A file that set
`notifications.on_done` keeps its choice for errors too.

A stray `idle` report of a program no longer hides a permission the Claude
Code plugin reports: a new shell prompt drops `idle` reports, and an `idle`
alone never overrides a wait.

#### Claude titles its session, and can watch other sessions

Claude Code now gives its session a short title for the task it works on,
three to seven words such as "Fix login redirect bug", shown in the
sidebar. It only ever titles the session it runs in, and never replaces a
name you gave a session. Turn it off with **Claude titles its session**
(`claude.auto_title`) in Settings.

Claude can also read what another session of the same project shows and
wait for it: until a dev server prints that it is listening, or until
another Claude Code is done (the MCP tools `read_session` and
`wait_for_session`, and `termx session read` and `termx session wait`).
**Sessions Claude may read** (`mcp.read_scope`) opens every session.

Typing into another session (`send_to_session`, `termx session send`) is
off. Only you can turn it on, with **Allow typing into other sessions**
(`mcp.allow_send`); even then termx shows you the session and the exact
text, and types nothing unless you choose **Allow** within a minute. A
change to `mcp.*` made in `config.toml` outside Settings waits for you to
confirm it in the window.

#### Preview a path on hover, and PDF documents in the preview pane

Resting the pointer on a file path in a terminal for a moment shows a card
next to it with a quick look at the file: an image with its size, the first
page of a PDF, the first lines of a file (around the line the path points
at), a short excerpt of Markdown, the first entries of a folder, or the type,
size and date of anything else. The keyboard stays in the terminal; moving
away, scrolling, typing or Escape closes the card, and **Open in preview
pane** opens the file in the pane. A path outside the folders of the session
is never read on hover. `preview.hover` turns the card off, and
`preview.hover_delay_ms` sets how long to wait (350 ms by default), in
`config.toml` and in the settings.

The preview pane now shows PDF documents, a page at a time, with the way to
the other pages and a zoom. They are drawn with pdf.js, which comes with
termx: nothing in a document is run, and nothing is fetched.

#### Show what programs report about themselves (OSC 7501)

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

#### Resume sessions safely, and say why one is not resumed

A Claude Code session can now be started with launch flags, in the new-session
dialog. Only `--model`, `--fallback-model`, `--permission-mode` (never with
`bypassPermissions`), `--add-dir`, `--disallowedTools` and `--verbose` are used
again when it resumes or restarts: flags that skip permissions, such as
`--dangerously-skip-permissions`, or that may carry a secret, such as
`--mcp-config`, are never replayed, and only their names are kept.

A resume that fails is not tried again on its own: the session says "Resume
failed", shows its conversation, and offers to try resuming anyway or to start
fresh in its folder. A conversation that Claude Code no longer
has is not resumed either. A background command run through `sudo`, `doas` or
the like, and anything started while termx ran as root or as an administrator,
is never started again by termx. The pane of each such session says why it is
not resumed.

The state file is now readable by your user only on Windows too, and a state
file left readable by others by an older termx is made private when termx
starts.

### Fixes

#### Remove the dark frame around the terminal in light themes

In a light theme, a dark band showed around the terminal: the margin between
the terminal and the edges of its pane kept the background of the default dark
theme. The pane now takes the background of the active theme, and follows it
when the theme changes or `config.toml` is edited, without a restart.

## 0.1.1 (2026-11-30)

### Features

#### Make the bottom of the sidebar compact

The bottom of the sidebar now takes two lines instead of about nine, so more
sessions fit. The first line has the name and version of termx and three
buttons: check for updates, notifications (a bell that shows whether they are
on) and a **⋯** menu. The second says where the Claude Code integration stands,
with an icon, and offers the one thing to do about it: Configure, Update,
Repair or Enable.

- The bell opens the notification settings ("When a session needs me", "Also
  when it’s done") and **Send test notification**.
- The **⋯** menu holds **Open log folder**, **Export diagnostics** and **Remove
  Claude Code integration…**, which still asks first.
- What needs you stays in sight: a dot on the update button when a new version
  is available, a warning when the system blocks notifications, and the problem
  when the integration has one.

## 0.1.0 (2026-11-29)

### Features

#### Give termx its own icon

termx has an icon of its own in the Dock, the taskbar and the application
menu: a dark tile with a prompt, a cursor and a session that needs you.

#### See what each Claude Code session is doing

With the termx plugin for Claude Code, each session shows whether Claude
is working, waiting for your permission, waiting for your answer, or done,
and termx can notify you and badge its icon when sessions wait. termx asks
before installing the plugin, shows exactly what it adds to your Claude
Code settings (two entries; your own hooks and settings stay as they are),
and can remove it again. The hooks send termx only the name of each event
and a few identifiers, never your prompts, commands or files, and do
nothing outside termx. Sessions also resume the right conversation after
`/clear` or `/resume`.

#### Configure termx with config.toml, by hand or in the settings

termx now reads `~/.config/termx/config.toml` (`%APPDATA%\termx\config.toml`
on Windows): the theme, the font, the terminal (scrollback, renderer, Option
as Meta, cursor, copy on select, OSC 52), the shell, the notifications, the
sidebar, the key bindings, the log level and the grace period of sessions.
Everything works without the file. Changes apply as soon as it is saved, with
no restart.

**Settings…** (Cmd+, on macOS, Ctrl+, elsewhere) edits the same file and
changes only the keys you change: your comments and your order stay. It has a
theme picker, and a key binding editor that refuses keys programs in the
terminal need.

A file with an error is never used: termx keeps the settings it had, and a
banner says what is wrong and where (line and column). Unknown keys are
ignored with a suggestion of the key you meant. Themes are TOML files in the
`themes` folder; termx-dark and termx-light are built in, and
`theme = "system"` follows the appearance of the system.

The width of the sidebar and the notification settings, which the window kept
on its own, move into the file.

#### Configure termx by asking Claude

Any Claude Code session running in termx can now change termx for you:
ask it to make the font bigger, use a light theme, bind a key or turn off
"done" notifications. **Configure termx with Claude**, at the bottom of the
sidebar, opens a Claude Code session for it.

- The termx plugin for Claude Code gains a skill that explains how termx is
  configured, an MCP server whose tools read and change the configuration,
  preview themes, change key bindings, list sessions and open a shell or Claude Code session, show a file
  and notify, and a `termx` command for scripts and for Claude's Bash tool
  (`termx config set font.size 16`, `termx theme list`, `--json`).
- Every change is validated before anything is written, and Claude is told
  what changed, so it can tell you and offer to put it back.
- These only work from inside termx. termx updates an installed plugin by
  itself; your Claude Code settings are not changed again.

#### Desktop app skeleton

termx now opens a desktop window on Windows, Linux and macOS. The window shows
a placeholder interface connected to the Rust core. It is not a usable
terminal yet.

#### Open the files a terminal prints, and see what changed, without leaving termx

File paths printed in a terminal are now links, when the file exists:
`src/app.ts`, `./run.sh`, `~/notes.md`, absolute and Windows paths, with a
line and column (`src/app.ts:12:5`, `app.ts(12,5)`, Python's
`File "x.py", line 3`) and `file://` links.

- Cmd+click (Ctrl+click on Windows and Linux) opens the file in a preview
  pane on the right of the window, at that line; with Shift it opens in
  your editor (VS Code when it is installed), at the line. Hovering a link
  says so.
- The preview shows code with colours and line numbers, Markdown rendered
  (without running anything the file holds, and without loading images
  from the web), images and folders. Cmd+F (Ctrl+F) searches the file
  while the preview has the focus. It follows the file as it changes, and
  goes back and forward through what it showed.
- **Show the diff** in the preview compares the file with Git, and
  **Changes** lists every changed file of the session's repository, to
  see what Claude changed: from the header of a pane, the menu of a
  session, or Shift+Cmd+G (Ctrl+Shift+G).
- Shift+Cmd+P (Ctrl+Shift+P) shows or hides the preview, and Shift+Cmd+O
  (Ctrl+Shift+O) previews the last file path the session printed.

#### Find the files your sessions print, and read them safely

termx can now tell which of the paths printed in a session (`src/main.rs:42:7`,
`./README.md`, `~/notes.md`, `C:\x\y.ts(12,3)`, Python tracebacks, `file://`
addresses) name a file or folder that exists, looking in the folder of the
session, its Git working tree and its project. It reads them for a read-only
preview (Markdown, code with its language, images, folders), shows what changed
in a file or a repository since the last commit with the `git` you have
installed, opens a file in Visual Studio Code at the line (or with the
application of your system), and follows a previewed file as it changes. The
window can only read the paths your sessions printed, through short-lived
tokens; see [Links to files and their preview](docs/links-and-preview.md).

#### Error logging and a diagnostics bundle

termx now keeps a log file on your machine and records errors and crashes in
it, so that a problem can be investigated after it happened. Nothing is sent
anywhere: you decide whether to share the log.

- **Open log folder** shows the log files in your file manager.
- **Export diagnostics** saves a zip with the log files and the versions of
  termx and of your system to your Downloads folder, ready to attach to a bug
  report.

The log never contains terminal output, typed input, environment variable
values or file contents, and your home directory is written as `~`. See
[Logging and diagnostics](https://github.com/Jibaru/termx/blob/main/docs/logging.md) for the details.

#### termx remembers its window and its sessions

termx now keeps a small state file on your machine, so that it starts the
way you left it.

- The window opens with the size and position it had, unless that would put
  it on a display that is no longer connected.
- The session you had on screen is shown again, waiting for you: press
  Enter to start it in the same folder. Nothing starts on its own, so a
  background command or Claude Code never runs again behind your back.
  Programs are not kept running while termx is closed, and nothing that was
  printed in a terminal is stored.
- If Claude Code is not installed, a Claude Code session says so in plain
  words instead of showing a dead terminal. If your shell profile keeps the
  command from running (for example a `.zshrc` that starts another shell),
  termx says that instead of leaving you at a bare prompt.
- Closing a session or quitting termx ends everything the session started,
  including programs that ignore the hang-up signal and those started in
  the background.

Choosing a folder, running several sessions side by side and the sidebar
that lists them come next: this release lays the ground for them.

[What termx remembers](docs/state.md) says where the file is and what is in
it.

#### Run many sessions in one window, listed in a sidebar and shown in split panes

- A sidebar lists every session, grouped by project (a repository and its
  worktrees together), with background commands in a section of their own.
  Each row shows the title (on up to two lines, the whole of it in a
  tooltip), the kind of session, the Git branch, whether
  it runs (or why it failed, such as "Claude Code is not installed" or
  "Folder no longer exists") and when it last printed something. The
  sidebar can be resized and hidden.
- Reorder sessions and projects by dragging them or with Alt+Up and
  Alt+Down; rename a session by double-clicking it or with F2. The name you
  give always wins over the title its program sets; clearing it gives that
  title back.
- Start a session from a quick dialog: Claude Code, a shell or a background
  command, in a recent folder or one you choose. A shortcut starts another
  Claude Code session in the project you are in without asking anything.
- Split the main area side by side or stacked, drag the dividers, move
  between panes with the keyboard, and drop a session from the sidebar onto
  a pane.
- After a restart, your sessions come back without running: resume them one
  by one, or all at once from the banner.
- termx says so when your changes are not being saved, for instance on a
  full disk or in a second termx window.
- Reloading the window, or the window coming back after a crash, no longer
  stops anything: running sessions carry on and their terminals are
  repainted. Restarting a session that runs asks first.
- On macOS, termx has a menu bar with the main actions and their
  shortcuts. Cmd+W closes the focused pane, never the window, and closing
  the window or quitting while sessions run asks first.
- States, kinds of session and the controls of the window are drawn with
  icons of their own, whose shapes tell the states apart without colour,
  in one palette shared with the terminal.

#### See which Claude Code session needs you

With many Claude Code sessions open, termx now tells you which ones are
waiting for you, once you let it install its Claude Code plugin.

- Each Claude session shows whether its agent is working, waiting for your
  permission, waiting for your answer, or done, on its row and in the header
  of its pane. Sessions that wait stand out: a magenta bar, a bold title,
  and a count on their project when it is collapsed.
- **Needs you**, at the top of the sidebar, lists the sessions that wait,
  the one waiting longest first. Shift+Cmd+A on macOS, Ctrl+Shift+A on
  Windows and Linux, goes to it; pressed again, to the next one.
- A notification tells you when a session starts to wait while you are
  looking elsewhere; a burst is one notification, and clicking it shows the
  session. The app icon shows how many sessions wait (on macOS and some
  Linux desktops). Notifications can be
  turned off, and turned on for finished sessions, at the bottom of the
  sidebar.
- The first time termx finds Claude Code it asks before installing anything,
  and shows the exact list of what the plugin adds before it can be
  installed. Hooks you already have are kept, and the plugin can be updated
  or removed from the bottom of the sidebar.

#### A real terminal

termx now opens your login shell in a real terminal, in your home directory,
instead of a placeholder.

- Colours (16, 256 and 24-bit), emoji and wide characters, clickable links
  (Cmd+click on macOS, Ctrl+click elsewhere) and 10,000 lines of scrollback.
- Copy and paste with Cmd+C and Cmd+V on macOS, and with Ctrl+Shift+C and
  Ctrl+Shift+V on Windows and Linux. Programs can copy to your clipboard, but
  never read it.
- Shift+Enter inserts a new line in Claude Code without running
  `/terminal-setup`. On macOS the left Option key works as Meta, while the
  right one still types characters such as á, ñ or @.
- A program that prints faster than the screen can draw is slowed down
  instead of using more and more memory.
- When the shell exits, the terminal shows its exit code, and Enter starts a
  new one.
- Quitting termx ends the shells it started.

The dark theme and the font are fixed for now; settings come later.

#### Update termx from within termx

termx looks for a new release when it starts and every six hours, and
**Check for Updates…** (in the termx menu on macOS, at the bottom of the
sidebar everywhere) looks now. On macOS, on Windows and with the AppImage,
termx downloads the update, verifies its signature and shows _Update
available — Restart to update_; it never restarts on its own, and with
sessions running it asks first and offers **Update on quit**. Installed
from the `.deb`, termx links to the release to download instead.
`updates.check = false` in `config.toml` turns the automatic checks off.

### Fixes

#### Group the changes of the Claude Code setup dialog by file

When installing the Claude Code integration changes one file in several ways,
such as `~/.claude/settings.json`, the dialog now shows that file once, with
each change below it.

#### More robust and more careful logging

The log now holds up better when things go badly wrong, and is more careful
about what ends up in it.

- A repeating error no longer pushes the error that started it out of the log:
  repeats are counted instead of written, and the first warnings and errors of
  each launch are kept in a file of their own.
- A slow or stalled disk can no longer freeze termx while it logs an error.
- A crash is recorded even when the log file itself cannot be written.
- Tokens, passwords and keys that turn up in an error message are replaced by
  `<redacted>`, and your user name is recognised in more spellings. Ordinary
  text that only resembles a home directory, such as `src/home/Home.tsx`, is
  no longer changed.
- Log files of a termx window that is still running are never cleaned up by
  another one, and files that are links or belong to someone else are never
  exported.

[Logging and diagnostics](https://github.com/Jibaru/termx/blob/main/docs/logging.md)
describes exactly what is guaranteed and what is best effort. As before,
nothing is sent anywhere, and you should skim a diagnostics bundle before
attaching it to a public issue.

#### Ask macOS before sending notifications, and say when they are off

termx now asks macOS whether it may show notifications when you install
the Claude Code integration, or before its first notification, and checks
again before each one, so turning them back on works at once. When
notifications are turned off for termx, the bottom of the sidebar says so
and opens System Settings. **Send test notification** there checks that
they arrive.

#### A second termx window opens at once, and an update never interrupts a save

- Opening a second instance of termx while another one runs no longer
  takes up to three seconds. termx now waits only for an instance that is
  quitting, so that starting it again right after quitting still brings
  your sessions back.
- An update you chose to install on quit is no longer installed while
  termx may still be saving your workspace, on a disk too slow to finish
  in time. It is skipped this time, a warning is written to the log, and
  termx offers it again the next time it runs.
- Restarting into an update on macOS and Linux no longer risks ending
  termx in the middle of the restart.
- If something goes wrong while termx quits, it still exits instead of
  staying in the background without a window.
- The log now says how long quitting took in all, including installing
  an update.

#### Restart now never installs an update while your workspace is still saving

- On Windows, "Restart now" no longer runs the installer of an update when
  saving your workspace did not finish in time. The update is skipped this
  time, a warning is written to the log, and termx offers it again the next
  time it runs, as it already did when quitting.
- termx started while another instance quits no longer risks reading half
  of the file that says the other one is quitting, which could make it
  start without your sessions.
- If something goes wrong while termx quits (hiding the windows, or one of
  the steps of quitting), it still finishes quitting, and the log says what
  failed instead of saying that quitting ran out of time.

#### Quitting no longer freezes the window

Quitting termx with sessions running froze the window after you confirmed:
termx ended the sessions, saved the workspace and wrote out its log while
the window stayed on screen, and stopped responding until all of it was done.
That could take several seconds, and longer when a program ignored the
signal to end.

Now the window goes away as soon as you confirm. The rest happens in the
background, and termx exits within five seconds whatever happens:

- Programs that ignore the signal to end are killed after three seconds at
  most, even if `sessions.kill_grace_ms` is longer.
- A request from the `termx` command or a Claude Code hook that is still
  being handled no longer keeps termx from exiting, and Claude Code still
  hears that its sessions ended.
- Starting termx again right after quitting brings your sessions back
  instead of opening an empty window that saves nothing. On macOS, clicking
  its icon in the Dock while it is still quitting starts it again once it
  has quit.
- An update you chose to install on quit is installed once everything is
  saved, and is never cut short.

The same applies to quitting without being asked, such as when the Mac logs
out, restarts or shuts down. As before, no shell is left running and the
sessions come back, not running, the next time termx starts.

#### Ctrl+C interrupts programs on Windows however termx was started

When termx was started by a program that ignores Ctrl+C (some launchers,
`start /b`, a process started in a new process group), its terminals
inherited that, and Ctrl+C interrupted nothing in them. termx now gives its
terminals the default handling of Ctrl+C back.
