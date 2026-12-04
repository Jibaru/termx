---
default: minor
---

# Undo closing a session, go back and forward between sessions, and a command palette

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
