---
default: minor
---

# Configure termx with config.toml, by hand or in the settings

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
