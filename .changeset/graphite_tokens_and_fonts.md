---
default: minor
---

# A calmer look: graphite colours, the system font and fewer lines

The window is now neutral graphite with a single accent, blue. Amber means a
session needs you and red that something failed; nothing else in the window
is coloured, and the colours of the terminal are left to what programs print.
The built-in termx-dark and termx-light themes have the new colours; your own
themes keep working, and every colour they leave out comes from the new
built-in theme of the same appearance.

The window uses the font of the system on macOS (SF Pro) and Inter, which
termx now bundles, on Windows and Linux. Monospace is kept for paths,
branches, commands and code; times and counts use tabular figures. The
terminal uses SF Mono on macOS and the bundled JetBrains Mono on Windows and
Linux when `font.family` is empty, which is now its default. A font you set
in `font.family` still comes first.

Areas are told apart by their surfaces rather than by borders, and spacing,
corners, text sizes and the speed of transitions follow one scale. With
"reduce motion" turned on in the system, nothing moves.
