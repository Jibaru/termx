---
default: minor
---

# A source-list sidebar, a unified toolbar and the attention island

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
