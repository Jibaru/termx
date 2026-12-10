# Window appearance

termx looks like an application of the system it runs on. On macOS and on
Windows 11 the sidebar shows the material of the system behind it, which takes
on the colours of the desktop and of the windows under it. The terminals never
do: they are always painted on an opaque plane, so their text stays as sharp
and as fast to draw as in an opaque window.

| Platform                          | Title bar                                              | Behind the sidebar       | Terminals |
| --------------------------------- | ------------------------------------------------------ | ------------------------ | --------- |
| macOS                             | None: the traffic lights sit in the top of the sidebar | The sidebar material     | Opaque    |
| Windows 11 (build 22000 or later) | The title bar of Windows, with its caption buttons     | Mica                     | Opaque    |
| Windows 10                        | The title bar of Windows                               | The colours of the theme | Opaque    |
| Linux                             | The title bar of the desktop                           | The colours of the theme | Opaque    |

## macOS

The window has no title bar of its own. The page goes to the top of the
window, and the close, minimise and zoom buttons are laid over the top of the
sidebar, 20 points from the left edge and centred 30 points from the top. The
strip at the top of the terminals (the toolbar) and the top of the sidebar move
the window when dragged. A double click there does what **System Settings >
Desktop & Dock > Double-click a window's title bar to** says: zoom, fill (termx
zooms), minimise, or nothing.

Behind the sidebar is the sidebar material of macOS (`NSVisualEffectView`), the
one Finder and Mail use. Like theirs, it turns flat and grey while another
window is active, and the selected session turns grey too.

The material is turned off, and the sidebar painted with the colours of the
theme, while **Reduce transparency** or **Increase contrast** is on (System
Settings > Accessibility > Display). termx follows a change of either at once.

The material is dark under a dark theme and light under a light one: the
window takes the appearance of the theme, and follows the system with
`theme = "system"`.

### Not in the Mac App Store

A transparent window needs private API of AppKit, which Tauri enables with
`macOSPrivateApi` (`tauri.conf.json`) and the `macos-private-api` feature of
the `tauri` crate. Apple does not accept applications that use private API in
the Mac App Store, so termx cannot be distributed there as long as the window
is transparent. termx is distributed as a signed download and through its
updater only, which this does not affect.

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
(`forced-colors`) turns the material off in termx too.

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

| Attribute            | Values                      | Meaning                                                                |
| -------------------- | --------------------------- | ---------------------------------------------------------------------- |
| `data-platform`      | `macos`, `windows`, `linux` | The platform.                                                          |
| `data-titlebar`      | `overlay`, `native`         | `overlay`: the page goes under the traffic lights (macOS).             |
| `data-material`      | `vibrant`, `opaque`         | `vibrant`: the sidebar is transparent over the material of the system. |
| `data-window-active` | `true`, `false`             | `false` while another window has the focus.                            |

`data-material` is `opaque` until Rust answers, and whenever
`prefers-reduced-transparency`, `prefers-contrast: more` or `forced-colors`
match in the webview. The rules that follow these attributes are in
`src/styles/window.css`. Keep them there, and keep the terminal plane opaque:
never put `backdrop-filter`, or a translucent background, behind the canvas of
xterm.js. The WebGL renderer of xterm.js draws its glyphs on the opaque
background of the theme (`allowTransparency: false`); behind a translucent one
it would lose the contrast of its antialiasing and redraw more.
