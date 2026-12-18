<div align="center">

<img src="docs/assets/readme/banner.png" alt="termx: the terminal for running many Claude Code sessions" width="640">

**Run many Claude Code sessions at once, and always know which one needs you.**

[![CI](https://img.shields.io/github/actions/workflow/status/Jibaru/termx/ci.yml?branch=main&style=flat-square&label=CI)](https://github.com/Jibaru/termx/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Jibaru/termx?style=flat-square&color=00afff)](https://github.com/Jibaru/termx/releases/latest)
[![Platforms](https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-555?style=flat-square)](#install)
[![License: MIT](https://img.shields.io/badge/license-MIT-ff5fff?style=flat-square)](LICENSE)

[Install](#install) · [Features](#features) · [Configuration](#configuration) · [Configure with Claude](#configure-termx-with-claude) · [Privacy](#privacy) · [Contributing](#contributing)

<br>

<img src="docs/assets/readme/hero.gif" alt="termx on macOS: a Claude Code session asks to run a command, the attention island in the toolbar names it, Allow answers it from the popover, then Changes shows the diff of what Claude changed" width="100%">

</div>

## Why termx

Running several Claude Code sessions in terminal tabs works until one of them
stops to ask you something and you find out ten minutes later. termx is an
open-source terminal built around that problem:

- **Every session in one sidebar**, grouped by project, with a readable title,
  its Git branch and what its agent is doing.
- **It tells you who is waiting.** A session that waits for your permission or
  your answer shows in the attention island of the toolbar and is notified;
  allow or deny a command from there, or press one key to go to it.
- **See what Claude changed without leaving.** File paths in the terminal are
  links: rest the pointer on one for a quick look, and a preview pane shows the
  file, the PDF or its diff.
- **Nothing to lose on restart.** Sessions come back after termx restarts, and
  Claude Code resumes its conversation (`claude --resume`).
- **Yours.** 100% local: no account, no telemetry, no analytics. MIT licensed.

termx runs on macOS, Windows and Linux. It is built with
[Tauri 2](https://v2.tauri.app), React and [xterm.js](https://xtermjs.org).

On macOS it looks like an application of the system: the sidebar floats in the
window with the traffic lights in its top row, and is Liquid Glass on macOS 26
and later (the sidebar material of the system on macOS 15 and earlier). On
Windows 11 the sidebar shows Mica. The terminals always stay opaque. On macOS,
**Reduce transparency** or **Increase contrast** turns the material off. See
[Window appearance](docs/window-appearance.md).

## Install

Download the installer for your system from the
[latest release](https://github.com/Jibaru/termx/releases/latest).

| System                         | File                                                            |
| ------------------------------ | --------------------------------------------------------------- |
| macOS, Apple silicon (M1 to …) | `termx_<version>_aarch64.dmg`                                   |
| macOS, Intel                   | `termx_<version>_x64.dmg`                                       |
| Windows 10 and 11, 64-bit      | `termx_<version>_x64-setup.exe` (or the `.msi`)                 |
| Linux, 64-bit                  | `termx_<version>_amd64.AppImage` or `termx_<version>_amd64.deb` |

> [!NOTE]
> **termx is not signed with a paid certificate yet**, so macOS and Windows
> warn you the first time you open it; the steps below get past the warning.
> Every release has a `SHA256SUMS.txt` to check that the file you downloaded is
> the one that was published: `shasum -a 256 -c SHA256SUMS.txt --ignore-missing`
> on macOS and Linux, `Get-FileHash` in PowerShell.

<details>
<summary><b>macOS</b> (10.15 or later): getting past Gatekeeper</summary>

<br>

Not sure which Mac you have? Apple menu › About This Mac: "Chip: Apple M…" is
Apple silicon, "Processor: Intel" is Intel.

1. Open the `.dmg` and drag **termx** to **Applications**.
2. Open termx from Applications. macOS says it cannot verify the developer
   ("Apple could not verify termx is free of malware"). Click **Done** (or
   **Cancel**), not Move to Bin.
3. Open **System Settings › Privacy & Security**, scroll down to the message
   about termx and click **Open Anyway**, then confirm. On macOS 14 and
   earlier, you can instead right-click (Control-click) termx in Applications,
   choose **Open**, then **Open** again.

You only do this once. Or, in Terminal, remove the quarantine flag macOS put
on the download, then open termx normally:

```sh
xattr -dr com.apple.quarantine /Applications/termx.app
```

Run termx from Applications, not from the disk image: macOS runs an app that
is still in quarantine from a temporary read-only copy, which cannot update
itself.

</details>

<details>
<summary><b>Windows</b> (10 or 11, 64-bit): getting past SmartScreen</summary>

<br>

- **`-setup.exe`** (recommended) installs termx for your user only, without
  administrator rights.
- **`.msi`** installs it for every user of the machine, and asks for
  administrator rights. Use it to deploy termx with your own tools.

Windows SmartScreen says "Windows protected your PC" because the installer is
not signed yet: click **More info**, then **Run anyway**. Your browser may also
ask whether to keep the file: choose **Keep**.

termx uses Microsoft Edge WebView2, which is part of Windows 11 and of current
Windows 10; the installer gets it if it is missing.

</details>

<details>
<summary><b>Linux</b> (64-bit, glibc 2.35 or newer): AppImage or .deb</summary>

<br>

Ubuntu 22.04, Debian 12, Fedora 36 and later.

**AppImage**, which runs on most distributions and updates itself:

```sh
chmod +x termx_*_amd64.AppImage
./termx_*_amd64.AppImage
```

If it does not start and mentions FUSE, install FUSE 2
(`sudo apt install libfuse2t64` on Ubuntu 24.04, `libfuse2` on older
releases), or run it with `--appimage-extract-and-run`.

**`.deb`**, for Debian, Ubuntu and their derivatives:

```sh
sudo apt install ./termx_*_amd64.deb
```

It depends on `libwebkit2gtk-4.1-0` and `libgtk-3-0`, which apt installs.
termx installed this way tells you when a new version is out, with a link to
download it.

Notifications need a notification server (every desktop environment has one),
and links open with `xdg-open`.

</details>

### Updates

termx looks for a new release when it starts and every six hours; **Check for
Updates…** (in the termx menu on macOS, and the arrow button at the bottom of
the sidebar everywhere) looks now. It asks GitHub for the description of the
latest release and sends nothing about you.

On macOS, on Windows and with the AppImage, termx downloads the update in the
background and checks its signature, then shows **Update available — Restart
to update**. It never restarts on its own: if sessions are running, it asks
first and offers **Update on quit**. Installed from the `.deb`, it shows a link
to the new release instead. Turn the checks off with `updates.check = false`
(Settings › Updates).

## Quick start

1. Open termx. It starts with a shell.
2. Press <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>T</kbd>
   (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>T</kbd> on Windows and Linux), pick a
   folder and choose **Claude Code**.
3. The first time termx finds Claude Code, a banner asks whether it may install
   its Claude Code plugin, and shows the exact entries it would add to your
   Claude Code settings before you agree. The plugin tells termx which
   session is working, waiting for you or done; Claude Code 2.1.295 and later
   also says so in its own output, which termx reads without the plugin.
   Nothing is installed if you say no; [Claude Code in termx](docs/claude-code.md)
   says exactly what it changes.
4. Start more sessions the same way, or press
   <kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>N</kbd>
   (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>N</kbd>) for another Claude Code
   session in the same project.

## Features

### Every session in one sidebar

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/sidebar-dark.png">
  <img src="docs/assets/readme/sidebar-light.png" alt="The sidebar on its glass: sessions grouped by project, each with an icon for what its agent is doing, and a second line for those that wait or failed" width="280" align="right">
</picture>

The sidebar lists every session (Claude Code, a shell, a background command),
grouped by project: a Git repository and its worktrees form one group, a plain
folder its own, and background commands have a section of their own.

Each row shows a title you can read (the name you gave it, else the title its
program set), the kind, the Git branch or worktree, whether it runs, and how
long ago it last printed something.

For Claude Code, each row also shows what its agent is doing, with an icon of
its own:

- **Working**: Claude is on what you asked, with its progress when it says.
- **Needs permission**: it waits for you to allow a command or an edit.
- **Needs sign-in**: it waits for you to sign in or type a password.
- **Waiting for input**: it asked you a question, or its turn failed.
- **Done**: its turn ended, and it waits for your next message.
- **Error**: it failed.

Any other program can report the same way, in a shell or a background
command, through the Program Status Protocol (`OSC 7501`): termx shows its
state, its progress and its one-line message, with or without the Claude Code
plugin. See [Claude Code in termx](docs/claude-code.md#programs-that-report-their-own-status).

Each row also names the coding agent that runs in it, in small text at the
end of its title: Claude Code, Codex, Gemini CLI, Copilot, OpenCode, Crush,
Pi, Amp, Aider, Goose or Cursor. termx knows it from the hooks of Claude Code,
from what the program says of itself (`OSC 7501`), and on macOS and Linux from
the program in the foreground of the terminal; it never guesses, and a shell
where no agent runs shows nothing. The name is also in the header of the pane
and in the activity inbox. `sidebar.agent` turns it off.

Drag rows and groups to reorder them, double-click a row or press
<kbd>F2</kbd> to rename it, and split the main area into panes to watch several
sessions at once. Or let the sidebar sort itself: **Sort: Recently Used**, in
the menu at the bottom of the sidebar (or `sidebar.sort = "recent"`), puts the
sessions you used last first in each project, and the projects you used last
first. Only what you do counts (showing a session, focusing it, typing in it),
never what its agent does, and rows move only once the pointer has left the
sidebar.

<br clear="right">

### Know which session needs you

<img src="docs/assets/readme/island.gif" alt="A session asks to run a command: the attention island appears in the toolbar, its popover shows the whole prompt, Allow becomes clickable after a second, and the session carries on" width="100%">

When a session starts to wait for your permission or your answer, the
attention island in the middle of the toolbar names it and what it wants
("wants to run `pnpm test auth`"), and its row in the sidebar grows a second
line that says so. The island shows the session that has waited longest, with
a count of the others; click it for the list of all of them. For a permission
prompt of Claude Code, the list shows the whole prompt and offers **Deny**,
**Always Allow…** and **Allow**: termx types the key of that option into the
session, as you would, and only if the prompt on screen is still the one shown
(see [the attention island](docs/claude-code.md#the-attention-island)).
<kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>A</kbd>
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>A</kbd>) goes to the session; pressed
again, to the next.

<img src="docs/assets/readme/attention.gif" alt="Two sessions wait: Shift+Cmd+A goes to the one that has waited longest, then to the next, where the permission prompt is answered in the terminal" width="100%">

If you are not looking at it, termx sends one desktop notification after a
couple of seconds, so a permission you grant at once does not notify. Several
at once are one notification, and the same session is notified at most once
every 30 seconds. Click it to go to the session. The app icon counts the
sessions that wait, and those done or failed that you have not seen yet: on
the Dock, as an overlay on the Windows taskbar, and on Linux launchers that
support a badge.

Each status chooses what it sets off in **Settings › Alerts**: a notification,
a count on the badge, a short sound, or any mix. By default a wait and an error
notify and count, a finished session only counts, and nothing plays a sound.

<kbd>Cmd</kbd>+<kbd>.</kbd> (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>.</kbd>)
filters the sidebar: the sessions that wait, then those that work, then those
done or failed, then all of them again; a chip at the top says which and how
many, and a click on it shows everything. **Activity**
(<kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>I</kbd> or
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd>) lists in one place what needs
you, what failed, what finished unseen and what reports its progress, kept up
to date and grouped by what each wants; type a few words to find a session by
its title, project or message, the arrows move, <kbd>Enter</kbd> opens the
session.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/inbox-dark.png">
  <img src="docs/assets/readme/inbox-light.png" alt="The activity inbox: the sessions that need you, then those that failed, finished or work, each with its project, its state and its shortcut" width="100%">
</picture>

### Files and diffs, next to the terminal

<img src="docs/assets/readme/preview.gif" alt="Cmd+click a path printed by Claude to preview the file, then Shift+Cmd+G lists the changes of the repository and shows a diff" width="100%">

File paths a terminal prints are links once termx has checked the file exists:
relative and absolute paths, `src/app.ts:12:5`, Windows paths, Claude Code's
`Edit(src/app.ts)` and more. <kbd>Cmd</kbd>+click (<kbd>Ctrl</kbd>+click)
opens one in the preview pane; add <kbd>Shift</kbd> to open it in your editor
at its line.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/hover-pdf-dark.png">
  <img src="docs/assets/readme/hover-pdf-light.png" alt="The pointer rests on the path of a PDF printed by Claude Code, and a card shows its first page, with the number of pages and its size" width="400" align="right">
</picture>

Rest the pointer on a path for a moment and a card shows a quick look at it
next to the pointer: an image with its size, the first page of a PDF, the
first lines of a file (around the line it points at), Markdown rendered, the
first entries of a folder, or the type and size of anything else. The keyboard
stays in the terminal, and <kbd>Esc</kbd>, typing or moving away closes it.
`preview.hover` turns it off, and `preview.hover_delay_ms` sets how long to
wait.

<br clear="right">

The preview is read-only. It shows code with colours and line numbers,
Markdown rendered (its HTML is never run), images, PDF documents a page at a
time with a zoom, and folders, and follows the file as it changes on disk. **Changes**
(<kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>G</kbd>) lists the changed files of the
session's repository, which is what Claude changed, with the diff of each.
[Links to files and their preview](docs/links-and-preview.md) has the details.

### Sessions survive a restart

termx remembers your sessions, their layout and its window. When it starts
again, they come back without running: press <kbd>Enter</kbd> in a pane, click
**Resume**, or **Resume all** in the banner. Claude Code carries on with its
conversation (`claude --resume`), and a shell or a command starts again in the
same folder. Nothing printed or typed in a terminal is ever saved;
[What termx remembers](docs/state.md) lists what is.

A resume is never risky: only safe launch flags of Claude Code are replayed
(never `--dangerously-skip-permissions`), a resume that failed is not tried
again, and a command run through `sudo` or the like is never started again.
The pane says why a session is not resumed, and offers to start fresh in its
folder instead.

### Undo a close, go back, and a command palette

Closing a session ends its process. For a minute, a toast at the bottom of the
window offers **Undo**, and <kbd>Option</kbd>+<kbd>Cmd</kbd>+<kbd>T</kbd>
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd>) reopens the sessions closed
last, up to ten, one at a time. Undo does not bring the process back: the
session returns to its place in the sidebar with its name, folder and kind.
Claude Code starts again at once and carries on with its conversation, and a
shell starts in the same folder, under the rules of a restored session. A
background command comes back waiting for <kbd>Enter</kbd>, as after a restart,
and an elevated one is never run again.

<kbd>Cmd</kbd>+<kbd>[</kbd> and <kbd>Cmd</kbd>+<kbd>]</kbd>
(<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Left</kbd> and
<kbd>Alt</kbd>+<kbd>Shift</kbd>+<kbd>Right</kbd>) go back and forward through
the sessions you focused, as in a browser, skipping those closed since.
Alt+Left and Alt+Right stay with the terminal: shells move by words with them.

<kbd>Shift</kbd>+<kbd>Cmd</kbd>+<kbd>P</kbd>
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>) opens the command palette: type a few letters to find any command, with its
shortcut, or any session to go to it. <kbd>Cmd</kbd>+<kbd>Enter</kbd>
(<kbd>Ctrl</kbd>+<kbd>Enter</kbd>) on a command records a new shortcut for it:
press the keys, and if another command has them, choose **Swap** or
**Cancel**. The change is written to `config.toml` and applies at once.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/palette-dark.png">
  <img src="docs/assets/readme/palette-light.png" alt="The command palette over the window: a few letters find the commands Split right and Split down, with their shortcuts" width="100%">
</picture>

<details>
<summary><b>Keyboard shortcuts</b></summary>

<br>

| Action                                 | macOS             | Windows and Linux        |
| -------------------------------------- | ----------------- | ------------------------ |
| New session                            | Shift+Cmd+T       | Ctrl+Shift+T             |
| New Claude session in the same project | Shift+Cmd+N       | Ctrl+Shift+N             |
| Close session (asks if it runs)        | Shift+Cmd+W       | Ctrl+Shift+W             |
| Reopen the session closed last         | Option+Cmd+T      | Ctrl+Shift+Z             |
| Split right                            | Cmd+D             | Ctrl+Shift+D             |
| Split down                             | Shift+Cmd+D       | Ctrl+Shift+E             |
| Close pane (the session keeps running) | Cmd+W             | Ctrl+Shift+Alt+W         |
| Focus the pane in a direction          | Option+Cmd+arrow  | Ctrl+Shift+arrow         |
| Next and previous session              | Shift+Cmd+] and [ | Ctrl+Shift+] and [       |
| Back and forward (sessions focused)    | Cmd+[ and ]       | Alt+Shift+Left and Right |
| Go to session 1 to 9                   | Cmd+1 to 9        | Ctrl+Shift+1 to 9        |
| Show or hide the sidebar               | Cmd+B             | Ctrl+Shift+B             |
| Command palette                        | Shift+Cmd+P       | Ctrl+Shift+P             |
| Clear the screen and the scrollback    | Cmd+K             | Ctrl+Shift+K             |
| Settings                               | Cmd+,             | Ctrl+,                   |
| Go to the sidebar                      | Cmd+0             | Ctrl+Shift+0             |
| Go to the session waiting longest      | Shift+Cmd+A       | Ctrl+Shift+A             |
| Filter the sidebar by activity         | Cmd+.             | Ctrl+Shift+.             |
| Open the activity inbox                | Shift+Cmd+I       | Ctrl+Shift+L             |
| Show or hide the preview               | Option+Cmd+P      | Ctrl+Shift+Y             |
| Show the changes of the repository     | Shift+Cmd+G       | Ctrl+Shift+G             |
| Find in the preview                    | Cmd+F             | Ctrl+F                   |
| Preview the last file path printed     | Shift+Cmd+O       | Ctrl+Shift+O             |
| Rename the session (in the sidebar)    | F2                | F2                       |
| Copy the selection                     | Cmd+C             | Ctrl+Shift+C             |
| Paste                                  | Cmd+V             | Ctrl+Shift+V             |
| New line in Claude Code                | Shift+Enter       | Shift+Enter              |

On macOS the same actions are in the menu bar. None of them takes a key a
program in the terminal needs: Ctrl and Alt shortcuts, Escape, Shift+Tab and
the function keys all reach the terminal, which is why Windows and Linux use
Ctrl+Shift. On macOS, the left Option key is Meta and the right one types
characters (á, ñ, @, [ …). The bindings of the window can be changed in
`[keybindings]`.

</details>

## Configuration

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/settings-dark.png">
  <img src="docs/assets/readme/settings-light.png" alt="The settings of termx, in the manner of System Settings: a search field and the sections on the left, the Theme page on the right" width="100%">
</picture>

Everything works without configuring anything. To change the theme, the font,
the terminal, the shell, the key bindings or the alerts, open
**Settings…** (<kbd>Cmd</kbd>+<kbd>,</kbd> or <kbd>Ctrl</kbd>+<kbd>,</kbd>),
where the search above the sections finds any option, or edit `config.toml` in
any editor. Both change the same file, and a change
applies as soon as it is saved, without a restart.

| Platform     | File                                                  |
| ------------ | ----------------------------------------------------- |
| macOS, Linux | `~/.config/termx/config.toml` (or `$XDG_CONFIG_HOME`) |
| Windows      | `%APPDATA%\termx\config.toml`                         |

```toml
theme = "system"   # termx-dark, termx-light, or a theme of yours in themes/

[font]
family = "JetBrains Mono"
size = 15

[keybindings]
split_right = "mod+shift+right"
```

A file with an error is not used: termx keeps the settings it had and says
what is wrong and where. The settings window changes only the keys you change,
and keeps your comments and your order. [Configuration](docs/configuration.md)
lists every option.

## Configure termx with Claude

With the Claude Code integration installed, any Claude Code session in termx can
change termx when you ask: "make the font bigger", "use a light theme", "bind
Cmd+Shift+X to clear the terminal". The plugin gives Claude a
**`termx-config` skill**, a **`termx` MCP server** and the **`termx`
command**; **Configure**, next to "Claude Code" at the bottom of the sidebar,
opens a session for it. Every change is checked against the schema before it is
written, applied at once, and reported so that Claude can offer to put it back.

The same `termx` command works in any terminal of termx:

```sh
termx config set font.size 16
termx theme preview termx-light
termx session new --kind claude --cwd ~/work/app
termx open src/app.ts:12
```

Settings that choose the programs termx runs, what it logs and whether it
updates can only be changed by you. See
[Configuring termx with Claude](docs/configure-with-claude.md) and the
[socket protocol](docs/protocol.md).

## The termx command

`termx` also lets a coding agent, or a script of yours, work with the other
sessions of termx: find the session it runs in, look at a session without
reading its output, wait for it to finish, and follow what happens in a
project.

```sh
termx whoami --json
termx session inspect "Dev server"
termx session wait Tests --exit --timeout 600
termx events --json
termx skill status
```

Sessions are named by identifier, the end of one, their exact title, `self`
or `focused`; `--json` gives one JSON document for programs, and exit statuses
say what happened. Reading other projects and typing into other sessions are
off unless you allow them, every send and every install of the plugin waits
for your yes, and nothing ever runs a command for an agent. `termx guide`
prints the guide written for coding agents; [The termx command](docs/cli.md)
is the reference.

## Privacy

termx runs entirely on your machine. There is **no account, no telemetry and
no analytics**. It connects to the network for one thing, the update check (a
request to GitHub for the latest release), which you can turn off. What your
sessions do on the network is theirs.

termx keeps on your machine its settings, the list of your sessions and its
window (never what was printed or typed in a terminal), and a log of errors
that is never uploaded. To report a bug, **Export diagnostics** in the **⋯**
menu at the bottom of the sidebar saves a zip you can read before attaching it
to an [issue](https://github.com/Jibaru/termx/issues/new?template=bug_report.yml).
[Logging and diagnostics](docs/logging.md) says what the logs contain, and what
they never contain.

## Build from source

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 22 or newer,
[pnpm](https://pnpm.io) 11 and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) of your system.

```sh
git clone https://github.com/Jibaru/termx.git
cd termx
pnpm install
pnpm dev
```

[CONTRIBUTING.md](CONTRIBUTING.md#development-setup) covers the prerequisites
per platform, the tests and how the repository is organised.

## Contributing

Bug reports, ideas and pull requests are welcome. Read
[CONTRIBUTING.md](CONTRIBUTING.md) first: it explains the checks, the commit
conventions and the change files. The pictures in this README are generated
from the real frontend with `pnpm readme:assets`, in a browser that stands in
for the window of macOS: the glass behind the sidebar is an approximation of
Liquid Glass.

## License

termx is released under the [MIT License](LICENSE). The licences of the
software it includes are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md),
which also ships with every installer.

termx is an independent project and is not affiliated with or endorsed by
Anthropic, OpenAI, Google, GitHub, Microsoft, Anomaly, Charm, Earendil, Amp
Inc., Anysphere, Block or the Linux Foundation. Product names are used only
to identify compatible software. All trademarks belong to their owners.
