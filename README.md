# termx

[![CI](https://github.com/Jibaru/termx/actions/workflows/ci.yml/badge.svg)](https://github.com/Jibaru/termx/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

termx is an open-source terminal for Windows, Linux and macOS, made for
running many [Claude Code](https://claude.com/claude-code) sessions at once.
Every session (Claude Code, a shell, a background command) is listed in a
sidebar grouped by project and shown in panes you can split. termx marks the
sessions that wait for you, notifies you when one does, and takes you to it
with one key. It remembers your sessions and your window between runs. It
runs entirely on your machine.

## Screenshots

_Screenshots of the sidebar, split panes and a session that needs you will
be added here._

## Install

Download the installer for your system from the
[latest release](https://github.com/Jibaru/termx/releases/latest).

| System                         | File                                                            |
| ------------------------------ | --------------------------------------------------------------- |
| macOS, Apple silicon (M1 to …) | `termx_<version>_aarch64.dmg`                                   |
| macOS, Intel                   | `termx_<version>_x64.dmg`                                       |
| Windows 10 and 11, 64-bit      | `termx_<version>_x64-setup.exe` (or the `.msi`)                 |
| Linux, 64-bit                  | `termx_<version>_amd64.AppImage` or `termx_<version>_amd64.deb` |

**termx is not signed with a paid certificate yet**, so macOS and Windows
warn you the first time you open it. The steps below get past the warning;
`SHA256SUMS.txt`, attached to every release, lets you check that the file
you downloaded is the one that was published (`shasum -a 256 -c
SHA256SUMS.txt --ignore-missing` on macOS and Linux, `Get-FileHash` in
PowerShell).

### macOS

macOS 10.15 or later. Not sure which Mac you have? Apple menu › About This
Mac: "Chip: Apple M…" is Apple silicon, "Processor: Intel" is Intel.

1. Open the `.dmg` and drag **termx** to **Applications**.
2. Open termx from Applications. macOS says it cannot verify the developer
   ("Apple could not verify termx is free of malware"). Click **Done** (or
   **Cancel**), not Move to Bin.
3. Open **System Settings › Privacy & Security**, scroll down to the
   message about termx and click **Open Anyway**, then confirm. On macOS
   14 and earlier, you can instead right-click (Control-click) termx in
   Applications, choose **Open**, then **Open** again.

You only do this once. Or, in Terminal, remove the quarantine flag macOS
put on the download, then open termx normally:

```sh
xattr -dr com.apple.quarantine /Applications/termx.app
```

Run termx from Applications, not from the disk image: macOS runs an app
that is still in quarantine from a temporary read-only copy, which cannot
update itself.

### Windows

Windows 10 or 11, 64-bit. termx uses Microsoft Edge WebView2, which is
part of Windows 11 and of current Windows 10; the installer gets it if it
is missing.

- **`-setup.exe`** (recommended) installs termx for your user only, without
  administrator rights.
- **`.msi`** installs it for every user of the machine, and asks for
  administrator rights. Use it to deploy termx with your own tools.

Windows SmartScreen says "Windows protected your PC" because the installer
is not signed yet: click **More info**, then **Run anyway**. Your browser
may also ask whether to keep the file: choose **Keep**.

### Linux

64-bit, with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and
later).

- **AppImage**: runs on most distributions and updates itself.

  ```sh
  chmod +x termx_*_amd64.AppImage
  ./termx_*_amd64.AppImage
  ```

  If it does not start and mentions FUSE, install FUSE 2 (`sudo apt
install libfuse2t64` on Ubuntu 24.04, `libfuse2` on older releases), or
  run it with `--appimage-extract-and-run`.

- **`.deb`** for Debian, Ubuntu and their derivatives:

  ```sh
  sudo apt install ./termx_*_amd64.deb
  ```

  It depends on `libwebkit2gtk-4.1-0` and `libgtk-3-0`, which apt installs.
  termx installed this way tells you when a new version is out, with a link
  to download it; install it the same way.

Notifications need a notification server (every desktop environment has
one), and links open with `xdg-open`.

### Updates

termx looks for a new release when it starts and every six hours, and
**Check for Updates…** (in the termx menu on macOS, and the arrow button at
the bottom of the sidebar everywhere) looks now. It asks GitHub for the description of the
latest release and sends nothing about you.

- On macOS, on Windows and with the AppImage, termx downloads the update in
  the background and checks its signature, then shows **Update available —
  Restart to update**. It never restarts on its own. If sessions are running,
  it asks first, and offers **Update on quit**: the update is then installed
  when you quit termx, and the next start is the new version.
- Installed from the `.deb`, it shows a link to the new release instead.
- On macOS, macOS may ask again whether to open termx after an update, since
  the app is not signed by an identified developer.

Turn the automatic checks off with `updates.check = false` in `config.toml`
(Settings › Updates).

## First run

termx opens with a shell. To start Claude Code, press
Shift+Cmd+T (Ctrl+Shift+T on Windows and Linux), pick a folder and choose
Claude Code. Your sessions come back, not running, the next time termx
starts.

The first time termx finds Claude Code it asks, in a banner, whether it may
install its Claude Code plugin, and shows the exact entries it would add to
your Claude Code settings before you agree. The plugin is what lets termx
show which session is working, waiting for you or done, and lets Claude
change termx's settings for you. Nothing is installed if you say no, and
**Remove Claude Code integration…**, in the **⋯** menu at the bottom of the
sidebar, takes it out again.
[Claude Code in termx](docs/claude-code.md) says exactly what it changes.

## Features

### Sessions

The sidebar lists every session, grouped by project: a Git repository and
its worktrees form one group, a plain folder its own. Background commands
have a section of their own. Each row shows the title (the name you gave it,
else the title its program set), the kind, the Git branch, whether it runs,
and how long ago it last printed something. Drag rows and groups to reorder
them, or use Alt+Up and Alt+Down; double-click a row, or press F2, to rename
it (an empty name gives the automatic title back). Right-click a row for
everything else.

When termx starts again, your sessions come back without running. Press
Enter in a pane, click Resume, or Resume all in the banner: Claude Code
carries on with its conversation, a shell or a command starts again in the
same folder.

| Action                                 | macOS             | Windows and Linux  |
| -------------------------------------- | ----------------- | ------------------ |
| New session                            | Shift+Cmd+T       | Ctrl+Shift+T       |
| New Claude session in the same project | Shift+Cmd+N       | Ctrl+Shift+N       |
| Close session (asks if it runs)        | Shift+Cmd+W       | Ctrl+Shift+W       |
| Split right                            | Cmd+D             | Ctrl+Shift+D       |
| Split down                             | Shift+Cmd+D       | Ctrl+Shift+E       |
| Close pane (the session keeps running) | Cmd+W             | Ctrl+Shift+Alt+W   |
| Focus the pane in a direction          | Option+Cmd+arrow  | Ctrl+Shift+arrow   |
| Next and previous session              | Shift+Cmd+] and [ | Ctrl+Shift+] and [ |
| Go to session 1 to 9                   | Cmd+1 to 9        | Ctrl+Shift+1 to 9  |
| Show or hide the sidebar               | Cmd+B             | Ctrl+Shift+B       |
| Settings                               | Cmd+,             | Ctrl+,             |
| Go to the sidebar                      | Cmd+0             | Ctrl+Shift+0       |
| Go to the session waiting longest      | Shift+Cmd+A       | Ctrl+Shift+A       |
| Show or hide the preview               | Shift+Cmd+P       | Ctrl+Shift+P       |
| Show the changes of the repository     | Shift+Cmd+G       | Ctrl+Shift+G       |
| Preview the last file path printed     | Shift+Cmd+O       | Ctrl+Shift+O       |
| Rename the session (in the sidebar)    | F2                | F2                 |

On macOS the same actions are in the menu bar. Cmd+W closes the focused
pane and never the window; with one pane it does nothing. Closing the window
or quitting while sessions run asks first: they stop, and come back, not
running, the next time termx starts.

These never take a key a program in the terminal needs: Ctrl and Alt
shortcuts (Ctrl+C, Ctrl+R, Ctrl+B...), Escape, Shift+Tab and the function
keys all reach the terminal. That is why Windows and Linux use Ctrl+Shift,
and why F2 renames only while the sidebar has the keyboard.

### Claude Code

Each row of a Claude Code session can show what Claude is doing: working,
waiting for your permission or your answer, or done. termx learns it from
a Claude Code plugin of its own, installed only if you agree; see
[Claude Code in termx](docs/claude-code.md) for exactly what that changes
and what the plugin sends.

#### Which session needs you

The first time termx finds Claude Code it asks, with a banner, and shows
the exact list of entries the plugin adds before you can install it.
Hooks you already have are kept, and **Remove Claude Code integration…**,
in the **⋯** menu at the bottom of the sidebar, takes the plugin out again.
If you said not now, **Enable…**, next to "Claude Code" at the bottom of
the sidebar, asks again. When another `termx` entry is
already in your Claude Code settings, or managed settings turn hooks off,
termx says so there and installs nothing.

- A session that waits for you is marked on its row (a magenta bar and
  icon, a bold title) and in the header of its pane. A collapsed project
  says how many of its sessions wait.
- **Needs you**, at the top of the sidebar, lists them, the one that has
  waited longest first. Shift+Cmd+A (Ctrl+Shift+A on Windows and Linux)
  goes to that one; pressed again, to the next. **Next Session That Needs
  You**, in the View menu, goes through them in the order of the sidebar.
- When a session starts to wait and you are not looking at it (the window
  is in the background or hidden, or no pane shows it), termx sends one
  notification, after a couple of seconds, so that a permission granted at
  once does not notify. If you were looking at it and then look away while
  it still waits, it is notified then. Several at once are one
  notification, and the same session is notified at most once every 30
  seconds: a new wait within that time is notified once they are over, if
  it still waits. Click a notification to go to the session. The icon of
  termx shows how many sessions wait, where the system shows such a badge.
  The bell at the bottom of the sidebar opens the notification settings:
  "When a session needs me" turns notifications off; "Also when it’s done"
  turns them on for finished sessions.
- A session whose state termx can no longer vouch for is shown dimmed,
  with when it last reported, and never as waiting.

### Configuring termx with Claude

With the integration installed, any Claude Code session in termx can change
termx when you ask ("make the font bigger", "use a light theme"), through a
skill, an MCP server and the `termx` command of the plugin; **Configure**,
next to "Claude Code" at the bottom of the sidebar, opens a session for it.
Every change is validated before it is written and applied at once. See
[Configuring termx with Claude](docs/configure-with-claude.md), and the
[socket protocol](docs/protocol.md) the command and the server speak.

### Files and changes

File paths a terminal prints are links once termx has checked that the
file exists: relative paths (`src/app.ts`, `./run.sh`, `../x.md`), `~/`
and absolute paths, Windows paths (`C:\x\y.txt`),
bare file names with an extension (`README.md`), `file://` links, and the
line and column that compilers and tracebacks add (`src/app.ts:12:5`,
`app.ts(12,5)`, `File "x.py", line 3`). Quotes, brackets and the
punctuation that ends a sentence are left out. Version numbers, times,
ratios and URLs are never taken for paths, and neither is a path on
another machine (`\\server\share`, `//server/share`, `/net/server`, in
any spelling): looking one up would connect to that machine. Claude
Code's `Edit(src/app.ts)` and pytest's `tests/test_a.py::test_b` link to
their file. Only the rows on screen are
looked at, and nothing is while a program floods the terminal.

Cmd+click a path (Ctrl+click on Windows and Linux) to open it in the
preview, on the right of the window; add Shift to open it in your editor
at its line (VS Code when it is installed). The preview shows code and
text with colours, line numbers and the line the path pointed at,
Markdown rendered (its HTML is never run, and no image is loaded from
the web), images and folders. Cmd+F (Ctrl+F) searches the file while the
preview has the focus. It follows the file as it changes on disk.

**Changes**, in the header of a pane, in the menu of a session or with
Shift+Cmd+G (Ctrl+Shift+G), lists the changed files of the session's Git
repository: what Claude changed. Pick one to see its diff; the diff
button of the preview shows the same for the file shown.

### Using the terminal

| Action                         | macOS           | Windows and Linux            |
| ------------------------------ | --------------- | ---------------------------- |
| Copy the selection             | Cmd+C           | Ctrl+Shift+C or Ctrl+Insert  |
| Paste                          | Cmd+V           | Ctrl+Shift+V or Shift+Insert |
| Open a link in the browser     | Cmd+click       | Ctrl+click                   |
| Preview a file path            | Cmd+click       | Ctrl+click                   |
| Open a file path in the editor | Shift+Cmd+click | Ctrl+Shift+click             |
| New line in Claude Code        | Shift+Enter     | Shift+Enter                  |
| Restart after the shell exited | Enter           | Enter                        |

- **Shift+Enter** sends the same sequence as Option+Enter (`ESC` followed by
  Enter), which Claude Code reads as "new line" without any setup. Do not run
  `/terminal-setup` for it.
- On macOS, the **left Option key is the Meta key**, as Claude Code and
  shells expect for shortcuts such as Option+B. The **right Option key types
  characters** as usual: á, ñ, ¿ and, on keyboards that need Option for them,
  @ # [ ] { } \ | ~. Option+Enter inserts a new line in Claude Code with
  either key.
- Programs may copy to your clipboard (the OSC 52 escape sequence, used by
  Claude Code's `/copy` and by tmux). They can never read it.
- The scrollback keeps 10,000 lines.

Not there yet: the kitty keyboard protocol, font ligatures, inline images
and search in the terminal.

## Configuration

Everything works without configuring anything. To change the theme, the
font, the terminal, the shell, the key bindings or the notifications, open
**Settings…** (Cmd+, on macOS, Ctrl+, on Windows and Linux) or edit
`config.toml` in a text editor: both change the same file, and a change applies
as soon as it is saved, without a restart.

| Platform     | File                                                  |
| ------------ | ----------------------------------------------------- |
| macOS, Linux | `~/.config/termx/config.toml` (or `$XDG_CONFIG_HOME`) |
| Windows      | `%APPDATA%\termx\config.toml`                         |

Themes are TOML files in the `themes` folder next to it; `termx-dark` (the
default) and `termx-light` are built in, and `theme = "system"` follows the
appearance of the system. A file with an error is not used: termx keeps the
settings it had and says what is wrong and where. The settings change only
the keys you change, and keep your comments and your order.
[Configuration](docs/configuration.md) lists every option.

```toml
theme = "system"

[font]
family = "JetBrains Mono"
size = 15

[keybindings]
split_right = "mod+shift+right"
```

## The `termx` command

Inside a terminal of termx, and in Claude's Bash tool once the plugin is
installed, the `termx` command reads and changes the settings, the theme
and the key bindings, lists and opens sessions, opens a file in the preview
and sends a notification:

```sh
termx config set font.size 16
termx theme preview termx-light
termx session new --kind claude --cwd ~/work/app
termx open src/app.ts:12
```

Ask a Claude Code session in termx to "make the font bigger" and it uses
the same commands. Settings that choose the programs termx runs, what it
logs and whether it updates can only be changed by you.
[Configuring termx with Claude](docs/configure-with-claude.md) lists every
command.

## Privacy

termx runs entirely on your machine. There is no account, no telemetry and
no analytics. It connects to the network for one thing: the update check
above, a request to GitHub for the latest release, which you can turn off.
What your sessions do on the network is theirs.

termx keeps on your machine its settings, the list of your sessions and its
window (never what was printed or typed in a terminal), and a log of errors.

## Logs and bug reports

termx records errors and crashes in a log file on your machine; nothing is
uploaded.

| Platform | Logs                                                         |
| -------- | ------------------------------------------------------------ |
| macOS    | `~/Library/Logs/termx`                                       |
| Linux    | `$XDG_STATE_HOME/termx/logs`, or `~/.local/state/termx/logs` |
| Windows  | `%LOCALAPPDATA%\termx\logs`                                  |

To report a problem:

1. Choose **Export diagnostics** in the **⋯** menu at the bottom of the
   sidebar. termx saves a
   zip of its logs and of facts about your system (versions, never the
   contents of your terminals) and shows where.
2. Open the zip and skim it: it is plain text, and bug reports are public.
3. Open a [bug report](https://github.com/Jibaru/termx/issues/new?template=bug_report.yml)
   and attach the zip.

[Logging and diagnostics](docs/logging.md) explains what the logs contain
and what they never contain.

## What termx remembers

termx keeps its sessions, their layout and its window in a state file on
your machine, and nothing that was printed or typed in a terminal.
[What termx remembers](docs/state.md) says where the file is, what is in it
and what happens when two termx run at once.

## Build from source

See [CONTRIBUTING.md](CONTRIBUTING.md#development-setup) for the
prerequisites, how to build, run and test termx, and how the repository is
organised.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

termx is released under the [MIT License](LICENSE). The licences of the
software it includes are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md),
which also ships with every installer.
