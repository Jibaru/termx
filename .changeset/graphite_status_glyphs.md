---
default: minor
---

# One glyph per session says what it is doing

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
