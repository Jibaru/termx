---
default: minor
---

# A window that looks like the system's: the sidebar material on macOS, Mica on Windows 11

On macOS the window has no title bar strip any more: the traffic lights sit in
the top of the sidebar, and the sidebar shows the sidebar material of macOS
behind it, as in Finder and Mail. It turns grey while another window is active,
and so does the selected session. The strip above the terminals and the top of
the sidebar move the window; a double click there zooms, minimises or does
nothing, as **Desktop & Dock** says. **Reduce transparency** and **Increase
contrast** turn the material off, at once.

On Windows 11 the window has Mica behind it, and keeps the title bar of
Windows with its caption buttons and snap layouts. Windows 10 and Linux stay
opaque, as before. The terminals are always painted on an opaque plane, on
every platform.

The window now takes the appearance of the theme, light or dark, and follows
the system with `theme = "system"`.

The window appears only once it is painted, in the colours of its theme,
with no flash of another colour at launch. In full screen on macOS, the room
for the traffic lights goes away.

See
[Window appearance](https://github.com/Jibaru/termx/blob/main/docs/window-appearance.md).
