---
default: minor
---

# An activity inbox, a filter for the sidebar, and alerts per status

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
