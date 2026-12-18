---
default: minor
---

# Sort the sidebar by recent use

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
