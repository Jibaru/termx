---
default: minor
---

# Undo closing a session, go back and forward between sessions, and a command palette

Closing a session shows a toast, **Session closed — Undo**. For a minute,
**Undo** or Option+Cmd+T (Ctrl+Shift+Z on Windows and Linux) reopens the
sessions closed last, up to ten, one at a time: each comes back to its place in
the sidebar with its name, folder and kind. The process still ends when you
close a session; reopening starts it again the way a restored session resumes,
under the same rules: Claude Code carries on with its conversation and replays
only its safe launch flags, a shell starts in the same folder, a background
command runs again, and an elevated command does not.

Cmd+[ and Cmd+] (Alt+Shift+Left and Alt+Shift+Right on Windows and Linux) go
back and forward through the sessions you focused, like a browser, skipping
those closed since. Alt+Left, Alt+Right and Ctrl+- are left to the terminal:
shells and Claude Code use them.

Cmd+K (Ctrl+Shift+K) opens a command palette: type a few letters to find any
command, shown with its shortcut, or any session to go to it. On a command,
Cmd+Enter (Ctrl+Enter) records a new shortcut for it; if another command has
that shortcut, choose **Swap** or **Cancel**. The change is written to
`config.toml` like the settings write it and applies at once.

The four new shortcuts can be changed in `[keybindings]`
(`reopen_closed_session`, `focus_back`, `focus_forward`,
`open_command_palette`), in the settings and from the palette itself.
