# Configuration

termx works without any configuration. Everything it can change is in one
file, `config.toml`, which you can edit by hand, with the settings of termx
(**Settings…** in the termx menu, or Cmd+, on macOS and Ctrl+, on Windows and
Linux), or both. Changes apply as soon as the file is saved: no restart.

## Where the file is

| Platform     | File                                                                 |
| ------------ | -------------------------------------------------------------------- |
| macOS, Linux | `~/.config/termx/config.toml` (`$XDG_CONFIG_HOME/termx/config.toml`) |
| Windows      | `%APPDATA%\termx\config.toml`                                        |

The environment variable `TERMX_CONFIG_DIR` names another folder. Themes are
TOML files in the `themes` folder next to `config.toml`.

There is no file until you change a setting from termx or click **Open config
file** in the settings: termx then writes it with every option listed,
commented out, with its documentation and its default. Remove the `#` in front
of an option to change it. Options you never set keep their default, so a
better default in a later version of termx reaches you.

The settings screen and the file are the same thing. A change made in the
settings is written to the file, and only the key it changes: your comments,
the order of your keys and their layout stay as they are. A key you reset to
its default is removed, with its line, and nothing else.

## When the file has an error

termx never stops for a bad file. When the file (or the theme it names) cannot
be used, termx **keeps the settings it had**, the last ones that were valid,
and shows a banner at the top of the window with the first problem, where it
is (line and column) and what was expected:

```text
config.toml:12:8: font.size: expected a number from 6 to 72, found the string "big"
```

**Open config** opens the file; the banner goes away by itself once the file
is fixed and saved. The log has a `WARN` record with the line and the column,
never what the file says.

A key termx does not know is not an error: it is ignored, and termx says which
key you probably meant (`termx has no option "font.szie": it is ignored. Did
you mean "font.size"?`). The settings screen lists those warnings.

### Deprecated keys

Some keys of an older termx were replaced. termx still reads them, warns about
them, and moves them in the file (with their comments) the next time a change
is made from termx. `get_config` and `termx config get` read them too, as the
key that replaced them, so a tool written for the older termx reads back what
it wrote.

| Deprecated (termx 0.1)  | Read as                                        |
| ----------------------- | ---------------------------------------------- |
| `notifications.enabled` | `alerts.waiting_notify`                        |
| `notifications.on_done` | `alerts.done_notify` and `alerts.error_notify` |

Each new key is decided on its own, in this order:

1. The new key, when the file sets it.
2. Otherwise the deprecated key that it replaces, when the file sets it.
3. Otherwise the default.

So a file with `notifications.on_done = false` and `alerts.error_notify = true`
notifies errors (the new key wins) but not finished sessions (read from
`on_done`). Reading `notifications.on_done` back gives `alerts.done_notify`.

## Examples

A larger font, a light theme that follows the system, and the cursor as a bar:

```toml
theme = "system"

[font]
family = "JetBrains Mono"
size = 15

[terminal]
cursor_style = "bar"
```

Key bindings replace the default of an action. The same chord on every
platform, `"none"` to free a key, or a chord per platform:

```toml
[keybindings]
split_right = "none"
new_session = "mod+d"
close_pane = { macos = "cmd+alt+w", windows = "ctrl+shift+q", linux = "ctrl+shift+q" }
```

A chord is modifiers and a key joined by `+`, in any order: `mod` (Cmd on
macOS, Ctrl on Windows and Linux, so that one chord fits every platform),
`cmd` (Cmd on macOS, the Windows key elsewhere; also `super`), `ctrl`, `alt`
(Option on macOS), `shift`, then a letter, a digit, `f1` to `f24`, an arrow (`left`,
`right`, `up`, `down`), `enter`, `tab`, `space`, `escape`, `backspace`,
`delete`, `insert`, `home`, `end`, `pageup`, `pagedown`, or punctuation (`[`
`]` `\` `/` `-` `=` `,` `.` `;` `'` `` ` ``, also by name: `comma`,
`bracketleft`...). termx refuses a chord that a program in the terminal needs:
a key that types a character (alone, with Shift or with Alt), Ctrl with a
letter, a digit or `[ ] \ / -` (Ctrl+C, Ctrl+R, Ctrl+B...), and Escape, Tab,
Enter, the arrows and F1 to F12 alone or with one modifier. It also refuses a
chord another action already has, and checks a chord for every platform on
each of them (`mod+r` is Ctrl+R outside macOS, which the terminal needs). A
chord for every platform that names `cmd` is a warning: outside macOS it is
the Windows key; write `mod`, or a chord per platform. The settings write
the chords they capture with `mod`.

A chord written in the file wins over a default: an action whose default
chord the file gives to another action has no key (a warning says which), so
that a file stays valid when a new version of termx takes one of its chords
for a new default. Two actions the file gives the same chord are an error. A
change made by termx (the settings, the command palette, `termx keys set`,
Claude) is stricter: it is refused when the chord is another action's on any
platform, by default or not.

The command palette (`open_command_palette`, Shift+Cmd+P or Ctrl+Shift+P)
changes a binding too: select a command, press Cmd+Enter (Ctrl+Enter), then
the new chord. When the file has one chord for the action on every platform,
or none, it writes the new one with `mod`, like the settings; when that is
refused because the chord is a key of the terminal, or another action's, on
another platform (`mod+e` is Ctrl+E there), it writes it for this platform
alone (`{ macos = "cmd+e" }`). When the file has a chord per platform, only
this platform's changes. If another action has the chord on this platform,
it offers to swap the two on this platform (the other action takes the old
chord, or none) or to cancel. The change applies at once.

Some defaults avoid keys a program in a terminal uses. Going back and forward
through the sessions focused is Cmd+[ and Cmd+] on macOS, but Alt+Shift+Left
and Alt+Shift+Right on Windows and Linux: Alt+Left and Alt+Right move by words
in readline, zsh and fish, and Ctrl+- is Ctrl+\_, the undo of readline and
Claude Code. Reopening the session closed last is Option+Cmd+T and
Ctrl+Shift+Z: Shift+Cmd+T and Ctrl+Shift+T open a new session, and Cmd+Z is the
undo of text fields on macOS. The command palette is Shift+Cmd+P and
Ctrl+Shift+P, as in Visual Studio Code and Windows Terminal; clearing the
screen and the scrollback is Cmd+K, as in Terminal.app and iTerm2, and
Ctrl+Shift+K, as in Konsole. The preview moved to Option+Cmd+P, and to
Ctrl+Shift+Y on Windows and Linux: no termx shortcut or input method uses it,
and a program in the terminal still gets Ctrl+Y. Not Ctrl+Shift+Alt+P, which
AltGr+Shift+P types on some layouts of Windows.

## Themes

`theme` names a built-in theme, `termx-dark` (the default) or `termx-light`, a
file of the `themes` folder without `.toml`, or `"system"`, which uses
termx-dark while the system is dark and termx-light while it is light. Click
**Reveal themes folder** in the settings to open the folder.

The window takes the `appearance` of the theme, and so does the material of the
system behind the sidebar on macOS and Windows 11: see
[Window appearance](window-appearance.md).

A theme names its `appearance` and any colour it changes; every colour it
leaves out is the one of the built-in theme of the same appearance. Colours are
opaque, `#rrggbb` or `#rgb`. `themes/dim.toml`:

```toml
name = "Dim"
appearance = "dark"

[ui]
accent = "#5f87ff"
attention = "#ffb340"

[terminal]
background = "#101014"
foreground = "#dcdcdc"
```

The roles are those of the built-in themes:
[termx-dark](../crates/termx-config/src/themes/termx-dark.toml) and
[termx-light](../crates/termx-config/src/themes/termx-light.toml) list them
all, and [theme.schema.json](theme.schema.json) describes each. A theme whose
text is below 4.5:1 against its background, or a mark below 3:1, is used with a
warning that names the roles.

## Limits

termx reads `config.toml` and theme files only when they are regular files
(or links to one) of at most 1 MiB: a folder, a pipe or a device is an error,
never something termx waits on. It lists at most 100 themes, from the first
1,000 entries of the `themes` folder, and the first 100 problems of a file
(then "and N more"). A string or a list of the file has a size limit, far
above any real value: a theme name 64 characters, `font.family` 256, a
program and each argument 4,096 (the longest path Linux allows), `shell.args`
and `editor.command` 64 items, a key chord 64 characters.

When the file is emptied, or removed, while it had options, termx waits 2
seconds before it takes that as the change: editors that save by emptying
the file and writing it again never make termx apply the defaults for a
moment.

## For tools

[config.schema.json](config.schema.json) is the JSON Schema of `config.toml`,
generated from the code of termx; editors with a TOML language server use it
for completion with `#:schema
https://raw.githubusercontent.com/Jibaru/termx/main/docs/config.schema.json` as
the first line of the file. Programs change the file through
the `termx-config` crate (`load`, `schema_json`, `apply_patch`), which checks a
change and keeps the rest of the file as it is; a running termx picks the
change up within half a second.

A program that acts for you, driven by a model (the `termx` command, its MCP
server), cannot change the keys that run programs or belong to termx:
`shell.*`, `editor.*`, `log.*`, `updates.*`, `mcp.*` and `version`. It is
told _"This setting runs programs; change it yourself in Settings"_ (or,
for `log`, `updates`, `mcp` and `version`,
_"This setting belongs to termx and to you; change it yourself in
Settings"_), with the kind `requiresUser`. Only you, in the settings or the
file, can.

## Every option

`TERMX_LOG`, when set, wins over `log.level`. Changes to `shell` and
`sessions.kill_grace_ms` apply to the sessions started afterwards; every other
option applies at once.

<!-- BEGIN GENERATED REFERENCE: do not edit, see crates/termx-config/src/generate.rs -->
<!-- prettier-ignore-start -->
### Top level

| Key | Default | Description |
| --- | --- | --- |
| `version` | `1` | **Format version.** The version of the format of this file. termx writes it and updates files of an older version; leave it as it is. |
| `theme` | `"termx-dark"` | **Theme.** The colours of the window and of the terminal: `"system"` follows the appearance of the system (termx-dark or termx-light), any other value names a theme: a built-in one (`termx-dark`, `termx-light`) or a file in the `themes` folder next to this file, without `.toml`. |

### Font: `[font]`

| Key | Default | Description |
| --- | --- | --- |
| `font.family` | `""` | **Font family.** The font of the terminal. Empty, termx uses its own: SF Mono on macOS, and JetBrains Mono, which it bundles, on Windows and Linux. A font that is not installed falls back to that one, and the symbols of Powerline prompts come from MesloLGS NF when it is installed. A CSS font list (`"Iosevka", monospace`) is used as it is. Before termx 0.3 the default was MesloLGS NF: a prompt that is drawn for it, such as Powerlevel10k, keeps its look with `font.family = "MesloLGS NF"`. |
| `font.size` | `14.0` | **Font size.** In points (CSS pixels). From 6 to 72. |
| `font.line_height` | `1.0` | **Line height.** The height of a line, as a multiple of the height of the font. From 0.8 to 3. |

### Terminal: `[terminal]`

| Key | Default | Description |
| --- | --- | --- |
| `terminal.scrollback` | `10000` | **Scrollback.** How many lines each terminal keeps above the screen. From 0 to 1000000. |
| `terminal.renderer` | `"auto"` | **Renderer.** What draws the terminal. Choose `dom` if WebGL draws garbled text on a machine. One of `"auto"`: WebGL, and the DOM renderer when WebGL is unavailable or its context is lost; `"webgl"`: WebGL, started again when its context is lost; `"dom"`: Never WebGL: slower, but right where WebGL draws garbled text. |
| `terminal.option_as_meta` | `"left"` | **Option as Meta (macOS).** Which Option keys send Meta (Escape and the key), as Claude Code and shells expect for shortcuts such as Option+B, instead of typing the characters of the keyboard layout. Option+Enter is a new line in Claude Code with every setting. Only macOS has it. One of `"left"`: The left Option key is Meta, the right one types characters; `"both"`: Both are Meta: Option cannot type characters; `"none"`: Both type characters: Meta shortcuts need Escape. |
| `terminal.cursor_style` | `"block"` | **Cursor style.** One of `"block"`: A block over the character; `"underline"`: A line under the character; `"bar"`: A thin line before the character. |
| `terminal.cursor_blink` | `false` | **Blinking cursor.** |
| `terminal.copy_on_select` | `false` | **Copy on select.** Copy text to the clipboard as soon as it is selected. |
| `terminal.osc52_write` | `true` | **Programs may copy (OSC 52).** Whether programs may put text on the clipboard with the OSC 52 escape sequence, as Claude Code's `/copy` and tmux do. They can never read it. |

### Shell: `[shell]`

| Key | Default | Description |
| --- | --- | --- |
| `shell.program` | `""` | **Shell program.** The absolute path of the shell of shell sessions, which also starts Claude Code and background commands. Empty: your login shell (`$SHELL`, or PowerShell on Windows). Applies to sessions started afterwards. |
| `shell.args` | `[]` | **Shell arguments.** The arguments of the shell of shell sessions. Empty: started as a login shell. |

### Editor: `[editor]`

| Key | Default | Description |
| --- | --- | --- |
| `editor.command` | `[]` | **Editor command.** The program, then its arguments, that opens a file of a link (Cmd+Shift+click, Ctrl+Shift+click elsewhere). `{file}`, `{line}` and `{column}` are replaced: `["zed", "{file}:{line}:{column}"]`. Empty: Visual Studio Code when it is installed, else the application of the system. |

### Preview: `[preview]`

| Key | Default | Description |
| --- | --- | --- |
| `preview.hover` | `true` | **Preview on hover.** Show a small preview of a file or folder when the pointer rests on its path in the terminal: an image, the first page of a PDF, the first lines of a file, the first entries of a folder. Cmd+click (Ctrl+click on Windows and Linux) still opens it in the preview pane. |
| `preview.hover_delay_ms` | `350` | **Hover delay.** In milliseconds: how long the pointer rests on a path before its preview is shown. From 100 to 3000. |

### Alerts: `[alerts]`

| Key | Default | Description |
| --- | --- | --- |
| `alerts.waiting_notify` | `true` | **Notify when a session needs me.** A notification of the system when a session waits for your permission, your answer or your sign-in, and you are not looking at it. |
| `alerts.waiting_badge` | `true` | **Count sessions that need me on the app icon.** Sessions that wait for you count in the badge of the app icon. |
| `alerts.waiting_sound` | `false` | **Play a sound when a session needs me.** |
| `alerts.done_notify` | `false` | **Notify when a session is done.** A notification of the system when a session finishes what it was asked and you are not looking at it. |
| `alerts.done_badge` | `true` | **Count sessions done and not seen on the app icon.** Sessions that finished count in the badge of the app icon until you have seen them. |
| `alerts.done_sound` | `false` | **Play a sound when a session is done.** |
| `alerts.error_notify` | `true` | **Notify when a session fails.** A notification of the system when a session reports an error and you are not looking at it. |
| `alerts.error_badge` | `true` | **Count sessions failed and not seen on the app icon.** Sessions that failed count in the badge of the app icon until you have seen them. |
| `alerts.error_sound` | `false` | **Play a sound when a session fails.** |
| `alerts.sound_volume` | `60` | **Sound volume.** 0 is silent. The sounds are short, built into termx, and follow the limits of the notifications: once per wait, never for a session you are looking at, never more than one every few seconds. From 0 to 100. |

### Sidebar: `[sidebar]`

| Key | Default | Description |
| --- | --- | --- |
| `sidebar.width` | `280` | **Width.** In pixels. Dragging the edge of the sidebar changes it. From 200 to 520. |
| `sidebar.visible` | `true` | **Shown at start.** Whether the sidebar is shown when termx starts. Cmd+B (Ctrl+Shift+B) shows or hides it until termx quits. |
| `sidebar.sort` | `"manual"` | **Sort sessions.** The order of the sessions within each project, and of the projects. `"recent"` puts the sessions you used last (showed, focused or typed in, never what their program did) first, and the projects by their most recent session; background commands stay last. Rows move once the pointer leaves the sidebar. Dragging a session goes back to `"manual"`, keeping the order shown. Also in the menu of the sidebar and the command palette. One of `"manual"`: In the order you gave them, by dragging; `"recent"`: The most recently used first. |
| `sidebar.agent` | `"name"` | **Coding agent.** Which coding agent runs in a session (Claude Code, Codex, Gemini CLI...), at the end of its row, in the header of its pane and in the activity inbox. termx knows it from the hooks of Claude Code, from what the program says of itself, and on macOS and Linux from the program in the foreground of the terminal; it never guesses. One of `"off"`: Not shown; `"name"`: Its name, as text; `"logo"`: Its mark, where its owner allowed termx to use it; its name otherwise. |

### Key bindings: `[keybindings]`

| Key | Action | macOS | Windows and Linux |
| --- | --- | --- | --- |
| `new_session` | New session | `cmd+shift+t` | `ctrl+shift+t` |
| `new_sibling_session` | New Claude session in the same project | `cmd+shift+n` | `ctrl+shift+n` |
| `close_session` | Close session | `cmd+shift+w` | `ctrl+shift+w` |
| `reopen_closed_session` | Reopen the session closed last (within a minute) | `alt+cmd+t` | `ctrl+shift+z` |
| `split_right` | Split right | `cmd+d` | `ctrl+shift+d` |
| `split_down` | Split down | `cmd+shift+d` | `ctrl+shift+e` |
| `close_pane` | Close pane | `cmd+w` | `ctrl+shift+alt+w` |
| `focus_pane_left` | Focus the pane on the left | `alt+cmd+left` | `ctrl+shift+left` |
| `focus_pane_right` | Focus the pane on the right | `alt+cmd+right` | `ctrl+shift+right` |
| `focus_pane_up` | Focus the pane above | `alt+cmd+up` | `ctrl+shift+up` |
| `focus_pane_down` | Focus the pane below | `alt+cmd+down` | `ctrl+shift+down` |
| `next_session` | Next session | `cmd+shift+]` | `ctrl+shift+]` |
| `previous_session` | Previous session | `cmd+shift+[` | `ctrl+shift+[` |
| `focus_back` | Back to the session focused before | `cmd+[` | `alt+shift+left` |
| `focus_forward` | Forward to the session focused next | `cmd+]` | `alt+shift+right` |
| `jump_to_session_1` | Go to session 1 | `cmd+1` | `ctrl+shift+1` |
| `jump_to_session_2` | Go to session 2 | `cmd+2` | `ctrl+shift+2` |
| `jump_to_session_3` | Go to session 3 | `cmd+3` | `ctrl+shift+3` |
| `jump_to_session_4` | Go to session 4 | `cmd+4` | `ctrl+shift+4` |
| `jump_to_session_5` | Go to session 5 | `cmd+5` | `ctrl+shift+5` |
| `jump_to_session_6` | Go to session 6 | `cmd+6` | `ctrl+shift+6` |
| `jump_to_session_7` | Go to session 7 | `cmd+7` | `ctrl+shift+7` |
| `jump_to_session_8` | Go to session 8 | `cmd+8` | `ctrl+shift+8` |
| `jump_to_session_9` | Go to session 9 | `cmd+9` | `ctrl+shift+9` |
| `toggle_sidebar` | Show or hide the sidebar | `cmd+b` | `ctrl+shift+b` |
| `focus_sidebar` | Go to the sidebar | `cmd+0` | `ctrl+shift+0` |
| `rename_session` | Rename session (in the sidebar) (outside the terminal) | `f2` | `f2` |
| `jump_to_waiting_session` | Go to the session waiting longest | `cmd+shift+a` | `ctrl+shift+a` |
| `next_waiting_session` | Next session that needs you | none | none |
| `cycle_activity_filter` | Filter the sidebar: all, waiting, working, done or failed | `cmd+period` | `ctrl+shift+period` |
| `toggle_sidebar_sort` | Sort the sidebar: manual or recently used | none | none |
| `open_activity` | Open the activity inbox | `cmd+shift+i` | `ctrl+shift+l` |
| `open_settings` | Open the settings | `cmd+comma` | `ctrl+comma` |
| `toggle_preview` | Show or hide the preview | `alt+cmd+p` | `ctrl+shift+y` |
| `open_changes` | Show the changes of the repository | `cmd+shift+g` | `ctrl+shift+g` |
| `preview_last_path` | Preview the last file path printed | `cmd+shift+o` | `ctrl+shift+o` |
| `find_in_preview` | Find in the preview (while it has the focus) (in the preview) | `cmd+f` | `ctrl+f` |
| `open_command_palette` | Command palette: run a command, go to a session, change a shortcut | `cmd+shift+p` | `ctrl+shift+p` |
| `clear_scrollback` | Clear the screen and the scrollback of the terminal | `cmd+k` | `ctrl+shift+k` |

### Log: `[log]`

| Key | Default | Description |
| --- | --- | --- |
| `log.level` | `"info"` | **Log level.** How much termx writes to its log file. The `TERMX_LOG` environment variable, when set, wins. One of `"off"`: Nothing but panics; `"error"`: Failures only; `"warn"`: Failures and what termx recovered from; `"info"`: Lifecycle events as well; `"debug"`: Details for investigating a problem; `"trace"`: Everything. |

### Sessions: `[sessions]`

| Key | Default | Description |
| --- | --- | --- |
| `sessions.kill_grace_ms` | `3000` | **Kill grace period.** In milliseconds: how long a program has to end once its session is closed, before it is killed. Applies to sessions started afterwards. When termx quits, programs get at most 3000. From 0 to 60000. |

### Updates: `[updates]`

| Key | Default | Description |
| --- | --- | --- |
| `updates.check` | `true` | **Check for updates.** Whether termx asks GitHub, when it starts and every few hours, if a new version was released, and offers to install it. The request says nothing about you, your sessions or your files. **Check for Updates…** in the menu still works when this is off. |

### Claude Code: `[claude]`

| Key | Default | Description |
| --- | --- | --- |
| `claude.auto_title` | `true` | **Claude titles its session.** Whether Claude Code may give its own session a short title for the task it works on, shown in the sidebar. It never renames another session, and never replaces a name you gave: rename a session yourself to keep your name, clear the name to let Claude title it again. |

### Tools for Claude (MCP): `[mcp]`

| Key | Default | Description |
| --- | --- | --- |
| `mcp.read_scope` | `"project"` | **Sessions Claude may read.** Which sessions Claude may read and wait on (`read_session`, `wait_for_session`) from a session: `project`, those of the same project (its background commands included), or `all`. One of `"project"`: The sessions of the project of the session that asks, its background commands included; `"all"`: Every session. |
| `mcp.allow_send` | `false` | **Allow typing into other sessions.** Whether Claude may ask to type text and keys into another session (`send_to_session`). Even when on, termx shows you the session and the exact text first, and types nothing unless you choose Allow within a minute. Never into the session that asks. Only you can turn this on: tools may not change it. |

<!-- prettier-ignore-end -->
<!-- END GENERATED REFERENCE -->
