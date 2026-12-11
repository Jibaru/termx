# Window appearance

termx looks like an application of the system it runs on. On macOS and on
Windows 11 the sidebar shows the material of the system behind it, which takes
on the colours of the desktop and of the windows under it. The terminals never
do: they are always painted on an opaque plane, so their text stays as sharp
and as fast to draw as in an opaque window.

| Platform                          | Title bar                                              | Behind the sidebar       | Terminals |
| --------------------------------- | ------------------------------------------------------ | ------------------------ | --------- |
| macOS 26 and later                | None: the traffic lights sit in the top of the sidebar | Liquid Glass             | Opaque    |
| macOS 15 and earlier              | None: the traffic lights sit in the top of the sidebar | The sidebar material     | Opaque    |
| Windows 11 (build 22000 or later) | The title bar of Windows, with its caption buttons     | Mica                     | Opaque    |
| Windows 10                        | The title bar of Windows                               | The colours of the theme | Opaque    |
| Linux                             | The title bar of the desktop                           | The colours of the theme | Opaque    |

## macOS

The window has no title bar of its own. The sidebar floats over the window,
8 points from its edges, with corners rounded at 12 points, and the close,
minimise and zoom buttons sit in its top row, 20 points from the left edge of
the window and centred 30 points from the top. The strip at the top of the
terminals (the toolbar) and the top of the sidebar move the window when
dragged. A double click there does what **System Settings > Desktop & Dock >
Double-click a window's title bar to** says: zoom, fill (termx zooms),
minimise, or nothing.

On macOS 26 and later, the sidebar is Liquid Glass: an `NSGlassEffectView`
with the same rounded corners, placed behind the sidebar only. The page reports
the frame of the sidebar whenever it changes (`window_set_glass_frame`), and
termx moves the glass to it. On macOS 15 and earlier, the sidebar material
(`NSVisualEffectView`, the one Finder and Mail use) is behind the window, and
the page paints everything except the sidebar. Either way the page tints the
sidebar only lightly (`GLASS_TINT_ALPHA`, 12%), so that the material carries
the look. The secondary labels take the colour of the text at the alpha of the
system's secondary label. The labels keep 4.5:1 over the colour of the window.
Over a bright or busy desktop, legibility is the work of the material, which
adapts its tint to what is behind it, and has to be checked on a real Mac. The
sidebar material turns flat and grey while another window is active, and so
does the selected session.

The material is turned off, and the sidebar painted with the colours of the
theme, while **Reduce transparency** or **Increase contrast** is on (System
Settings > Accessibility > Display). termx follows a change of either at once.

The material is dark under a dark theme and light under a light one: the
window takes the appearance of the theme, and follows the system with
`theme = "system"`.

### The Mac App Store

`tauri.conf.json` sets `macOSPrivateApi` and the `tauri` crate the
`macos-private-api` feature. Since Tauri 2.12.1 both are no-ops: the code they
used to guard is always compiled in. They are kept so that the transparent
window cannot silently break on an older Tauri.

What touches private API is in wry, the webview layer of Tauri, and runs
whatever the flag says. To leave out the white background of the webview, wry
sets the private key `drawsBackground` of WebKit, through key-value coding. It
does that for a transparent window, and for any window with a background
colour. termx has always set `backgroundColor`, so builds made before this
change use it too. On macOS older than 12.3, wry also sets the private
`fullScreenEnabled` preference. App Review can reject an application that uses
non-public API, so this may matter for a Mac App Store submission. The
transparent window does not change that, and nothing about how termx is
distributed today: a signed download and its updater.

## Windows

On Windows 11 the window is transparent and has Mica behind it, the material of
Settings and File Explorer: the sidebar shows it, the terminals do not. termx
keeps the title bar of Windows instead of drawing its own: the minimise,
maximise and close buttons, the snap layouts that appear on the maximise
button, the window menu, double clicks and the dark title bar all keep working
as in every other application, with no code of termx in between. Mica covers
the title bar too, so the window still reads as one surface.

Mica follows **Personalization > Colors > Transparency effects** by itself: with
it off, Windows paints a flat colour in its place. A theme of **High contrast**
(`forced-colors`) turns the material off too: the page tells termx, which
removes Mica.

On Windows 10, or when the build of Windows cannot be read, the window is
opaque, as before: Windows 10 has no Mica, and its acrylic slows down moving
and resizing the window.

## Linux

The window is opaque, with the title bar of the desktop. Transparency in
WebKitGTK depends on the compositor, is missing on some desktops and costs
every frame, so termx does not ask for it.

## For contributors

What the window is made of is decided in Rust, in
`apps/desktop/src-tauri/src/appearance.rs` (`plan` and `material`, with their
tests), when the window is created: `tauri.conf.json` describes it with
`"create": false`, and termx creates it in `setup`, since whether it can be
transparent depends on the build of Windows. The page reads the result with
the `window_appearance` command and the `window-appearance-changed` event, and
`src/lib/windowAppearance.ts` writes it on the root element:

| Attribute       | Values                      | Meaning                                                                |
| --------------- | --------------------------- | ---------------------------------------------------------------------- |
| `data-platform` | `macos`, `windows`, `linux` | The platform.                                                          |
| `data-titlebar` | `overlay`, `native`         | `overlay`: the page goes under the traffic lights (macOS).             |
| `data-material` | `vibrant`, `opaque`         | `vibrant`: the sidebar is translucent over the material of the system. |

`data-material` is `opaque` until Rust answers, and whenever
`prefers-reduced-transparency`, `prefers-contrast: more` or `forced-colors`
match in the webview. The page then tells Rust (`window_set_page_opaque`),
which turns the native material off as well. `data-fullscreen` is `true` in the
native full screen of macOS. The traffic lights hide with the menu bar there,
so the page drops the room it keeps for them.

The window is created hidden, with the appearance of the configured theme. The
page shows it (`window_ready`) once it has applied the first appearance and the
theme, on the next task, without waiting for an animation frame: WebKit runs
none in a window that was never shown. If the page never says so, Rust shows the
window after 500 milliseconds, so termx never stays invisible.

The rules that follow these attributes are in
`src/styles/window.css`, which also greys every selection while another window
has the focus, from `data-window-focused` on `.app-shell` (set by `App`) and
the `--color-selected-inactive` token of `styles.css`. When vibrant, it sets `--surface-sidebar` to
`--material-sidebar`, which is `--color-surface` at `--material-alpha`
(`MATERIAL_ALPHA` in `theme/palette.ts`, whose contrast is tested). The page
background goes transparent so that the native material shows behind it. Keep
these rules there, and keep the terminal plane opaque:
never put `backdrop-filter`, or a translucent background, behind the canvas of
xterm.js. The WebGL renderer of xterm.js draws its glyphs on the opaque
background of the theme (`allowTransparency: false`); behind a translucent one
it would lose the contrast of its antialiasing and redraw more.
