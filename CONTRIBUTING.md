# Contributing to termx

Thanks for your interest in termx. The project is in early development, so
expect things to move quickly.

## Development setup

1. Install the [prerequisites](#prerequisites) for your platform.
2. Clone the repository and install the JavaScript dependencies:

   ```sh
   pnpm install
   ```

3. Start the app in development mode:

   ```sh
   pnpm dev
   ```

### Prerequisites

All platforms need:

- [Rust](https://rustup.rs) (the stable toolchain is selected automatically by
  `rust-toolchain.toml`)
- [Node.js](https://nodejs.org) 22 or newer
- [pnpm](https://pnpm.io) 11

Each platform also needs the Tauri system dependencies. The
[Tauri prerequisites guide](https://v2.tauri.app/start/prerequisites/) is the
authoritative reference; the short version is below.

#### Linux

On Debian and Ubuntu:

```sh
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev \
  build-essential \
  curl \
  wget \
  file \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev
```

For other distributions, see the Tauri prerequisites guide.

#### macOS

Install the Xcode Command Line Tools:

```sh
xcode-select --install
```

#### Windows

- [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
  with the "Desktop development with C++" workload
- [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/),
  which is already included in Windows 10 (version 1803 and later) and
  Windows 11

### Build, run and test

Install the JavaScript dependencies once:

```sh
pnpm install
```

Run the app in development mode, with hot reload for the frontend:

```sh
pnpm dev
```

Build the frontend, then the desktop binary and the hook sender of its
Claude Code plugin (`termx-cli`, which termx looks for next to itself;
`pnpm dev` builds it too):

```sh
pnpm build
cargo build -p termx-desktop -p termx-cli
```

The Tauri crate embeds the frontend, so `apps/desktop/dist` must exist before
any `cargo` command that compiles `termx-desktop`. Run `pnpm build` first.

Build a bundled application for the current platform:

```sh
pnpm tauri build
```

The installers of a release are built by the release workflow, with more
configuration (`src-tauri/tauri.release.conf.json`) and checks: see
[docs/releasing.md](docs/releasing.md).

Run the checks:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm lint
pnpm typecheck
pnpm test
```

Run the end-to-end tests, which open the real application (see
[End-to-end tests](#end-to-end-tests)):

```sh
pnpm e2e:build
pnpm e2e
```

### Architecture

termx is a [Tauri 2](https://v2.tauri.app) application.

| Path                     | What it is                                                     |
| ------------------------ | -------------------------------------------------------------- |
| `crates/termx-core`      | Rust library with the core logic. No UI or Tauri dependencies. |
| `apps/desktop/src-tauri` | Tauri shell that exposes the core to the webview.              |
| `apps/desktop/src`       | Frontend, written in React and TypeScript and built with Vite. |
| `e2e`                    | End-to-end tests, which drive the real application.            |
| `plugin`                 | The Claude Code plugin termx installs, as a template.          |
| `crates/termx-protocol`  | The wire protocol of the local socket of termx.                |
| `crates/termx-cli`       | `termx-cli`: the hook sender, the `termx` command, MCP server. |
| `crates/termx-claude`    | Installing, checking and removing the Claude Code plugin.      |

### Testing notifications on macOS

`pnpm dev` runs `target/debug/termx-desktop`, a bare binary that is not
inside an application bundle. macOS gives such a program no identity of
its own: it cannot ask whether termx may show notifications, and shows
them on behalf of Terminal, if at all (Terminal's notification settings
and Focus then decide). The sidebar footer says so ("Development build:
…"), and the log has one `WARN` at the first notification.

To test notifications, build the bundle and open it:

```sh
pnpm tauri build --debug --bundles app
open target/debug/bundle/macos/termx.app
```

That bundle has the identifier of termx (`io.github.jibaru.termx`), so
macOS asks once whether termx may send notifications, lists it in System
Settings › Notifications, and shows them as termx. **Send test notification**,
next to the notification settings at the bottom of the sidebar, asks for one
at once. The bundle uses the same state directory as `pnpm dev`
(`TERMX_STATE_DIR` changes it), so quit any other termx first. After the
first answer, change it in System Settings › Notifications › termx.

### Pictures of the README

The GIFs and screenshots of the README, in `docs/assets/readme/`, are made
from the real frontend, not drawn: `scripts/readme-assets/` runs it in
headless Chromium with Playwright, on a made-up workspace, and answers its
Tauri commands itself. Nothing starts termx, a shell or Claude Code, and
nothing of yours is read. Regenerate them after a change to the window:

```sh
pnpm --filter @termx/readme-assets exec playwright install chromium   # once
pnpm readme:assets              # everything but the banner
pnpm readme:assets hero         # one: hero, island, attention, preview, stills, banner
```

The window is shown as on macOS 26 (`scripts/readme-assets/demo/frame.html`):
a wallpaper, the window frame with its traffic lights, and the attributes of
the macOS window (`data-platform="macos"`, `data-titlebar="overlay"`,
`data-material="vibrant"`). Chromium cannot draw Liquid Glass, so the page
puts a blurred copy of the wallpaper behind the transparent sidebar instead.
Run it on a Mac, which has the fonts of the window (SF Pro and SF Mono). The
stills are made in the dark and the light theme, for the `<picture>` elements
of the README.

It needs `ffmpeg` on the `PATH`. The sessions, the terminal output and the
diffs are in `scripts/readme-assets/demo/fixture.ts`; what each recording
does is in `scripts/readme-assets/generate.mjs`. Look at the result before
committing it: every frame should be something termx really does.

The promo videos are made the same way, from the same harness, by
[scripts/promo](scripts/promo/README.md).

### App icon

The icon is drawn by a script, not by hand:
[scripts/icons/generate.py](scripts/icons/generate.py) writes the SVG sources
in `apps/desktop/src-tauri/icons/source/` and every icon Tauri bundles. Edit
the script, never the generated files, then run from the repository root:

```sh
python3 scripts/icons/generate.py   # sources, platform icons, then a listing
pnpm readme:assets banner           # the README banner shows the icon
```

It needs Python 3, `rsvg-convert` (librsvg), ImageMagick 7 (`magick`) and,
for `icon.icns`, macOS (`iconutil`). It runs `pnpm tauri icon` on
`source/icon.svg`, deletes the Android, iOS and Microsoft Store outputs, and
rebuilds the smallest sizes (`32x32.png`, the 16 and 32 pt entries of
`icon.icns` and the 16, 24 and 32 px entries of `icon.ico`) from
`source/icon-small.svg`, which is simplified to stay readable at that size.

`source/appearances/` holds the light, dark, clear and tinted versions of
macOS 26 and `source/layers/` the flat layers for Icon Composer. From those,
the script writes `icons/Icon.icon`, an Icon Composer document listed in
`bundle.icon`. On a Mac with Xcode 26 or newer, `pnpm tauri build` compiles
it with `actool` into `Assets.car`, the Liquid Glass icon of macOS 26, and
`icon.icns` stays the icon of older macOS. Without Xcode 26 (only the Command
Line Tools, or an older Xcode), the bundler logs `failed to get actool
version` or `actool version is less than 26`, skips it, and the app has the
`icon.icns` icon everywhere.

## Repository layout

```text
Cargo.toml                 Cargo workspace root: shared package metadata and lints
knope.toml                 Changelog and release configuration
deny.toml, about.toml      Licence policy of the dependencies, and how the notices
                           are collected (see Dependencies and licences)
THIRD_PARTY_NOTICES.md     Licences of the dependencies we ship (generated)
scripts/                   `pnpm notices` and `pnpm licenses:check`
  readme-assets/           `pnpm readme:assets`: the pictures of the README
  promo/                   The promo videos (Remotion), a pnpm project of its own;
                           see its README
.changeset/                Change files waiting for the next release
crates/
  termx-core/              Core library. Must not depend on Tauri or any UI code
  termx-protocol/          Wire protocol of the local socket; kept small
  termx-cli/               `termx-cli`: the hook sender of the plugin (`hook`), the
                           `termx` command and its MCP server (`mcp`)
    guide/                 The guide for coding agents (`termx guide`), by hand; the
                           skills of the plugin are made from it
  termx-claude/            The Claude Code plugin: installing, upgrading, checking
                           and removing it, for the window and `termx skill`.
                           termx-core re-exports it as `termx_core::claude`; kept
                           free of system frameworks, since `termx-cli` links it
  termx-config/            config.toml: its schema and themes, checks with line and
                           column, format-preserving changes, hot reload. Small on
                           purpose, so that the CLI can use it alone
    src/lib.rs             Public API and module declarations
    src/pty.rs             Pseudo-terminal handling
    src/session.rs         Terminal sessions: registry, output batching, flow control
    src/socket.rs          The local socket: authentication, versions, framing
    src/control.rs         What termx does with the requests of the socket
    src/workspace.rs       Sessions as the user sees them: model, projects and Git,
                           launching, layout, state file, change notifications
    src/preview.rs         Links to files printed by sessions: resolving, tokens,
                           reading, Git diffs, the external editor, watching
    src/diagnostics/       Logging, panic capture, redaction, diagnostics bundle
apps/
  desktop/                 The desktop application
    src/                   Frontend (React, TypeScript, Vite)
      components/          UI components: sidebar, panes, dialogs, banners
      config/              config.toml as the window applies it, and the settings
      keybindings/         Every shortcut of the window, per platform, and the keys
                           that must always reach the terminal
      terminal/            The xterm.js terminal: controller, key map, look, session store
      theme/               Colours by role, the fonts per platform, motion tokens
      assets/fonts/        Inter and JetBrains Mono for Windows and Linux (OFL)
      workspace/           The workspace as the window sees it: its store, what the
                           user can do (workbench), grouping, layout, wording
      updates/             What the window shows about updates, and the user's choices
      lib/ipc.ts           Typed wrappers around the Tauri commands, and their types
      lib/ipc.contract.json  Examples of what the two sides exchange (generated)
    src-tauri/             Tauri shell (Rust), depends on termx-core
      src/lib.rs           Application builder and command registration
      src/commands/        Tauri commands, one module per feature area
      src/logging.rs       Log directory per platform, logging start and stop
      src/e2e.rs           Hooks for the end-to-end tests, only in builds made for them
      src/terminal.rs      Terminals of the app: channels, window ownership, shutdown
      src/workspace.rs     Workspace of the app: state directory, change events, window
      src/preview.rs       Previews of the app: the image protocol, the change event
      src/contract.rs      Test that keeps lib/ipc.contract.json true to the Rust types
      src/updates.rs       Updates of termx: checking, downloading, installing on restart
      capabilities/        Tauri permissions granted to the windows
      icons/               Application icons, generated by scripts/icons/generate.py
      tauri.conf.json      Tauri configuration
      tauri.release.conf.json  What the release build adds: termx-cli, notices, updater
e2e/                       End-to-end tests, which drive the real application
  specs/                   The tests, one file per area
  src/                     The harness: starting the application, typing, reading the terminal
  helpers/                 The programs the tests run inside the terminal
docs/                      User documentation
plugin/                    The Claude Code plugin, as termx writes it (templates);
                           its skills/*/SKILL.md are generated (see Where things go)
```

### Where things go

- **Core logic** goes in `crates/termx-core`. Add a module file under `src/`
  and declare it in `src/lib.rs`. Keep this crate free of Tauri and UI
  dependencies.
- **A new Tauri command** goes in a module under
  `apps/desktop/src-tauri/src/commands/`. Declare new modules in
  `commands/mod.rs`, register the command in the `command_handlers!` list in
  `src-tauri/src/lib.rs`, and add a typed wrapper in
  `apps/desktop/src/lib/ipc.ts`. A command that can fail follows the pattern
  in [Logging conventions](#logging-conventions). Call it in
  `src-tauri/src/ipc_tests.rs` with the arguments the wrapper sends: that
  test goes through Tauri's IPC without opening a window, and is what
  catches an argument that is named differently on the two sides.
- **A type sent to or received from the frontend** is declared on both
  sides: in Rust, and in `lib/ipc.ts`. `lib/ipc.contract.json` holds an
  example of each, and a test on each side checks its types against it, so
  a change made on one side only fails. After changing such a type, update
  `lib/ipc.ts` and `ipc.contract.test.ts`, then write the examples again
  with `TERMX_UPDATE_CONTRACT=1 cargo test -p termx-desktop contract`.
- **A new option of `config.toml`** is a field of the types in
  `crates/termx-config/src/schema.rs`, with its default and its
  documentation (the first paragraph is its label). Write the generated files
  again with `TERMX_UPDATE_SCHEMA=1 cargo test -p termx-config`: the JSON
  Schema in `docs/` and the reference of `docs/configuration.md`, which the
  settings screen and the commented default file are drawn from. Then apply it
  where it is used (`apps/desktop/src/config/apply.ts` for the window,
  `src-tauri/src/config.rs` for the Rust side).
- **The guide for coding agents and the skills of the plugin** are written
  in `crates/termx-cli/guide/*.md`, which `crates/termx-cli/src/guide.rs`
  compiles into `termx-cli` (`termx guide`), adding the tables of commands,
  targets and exit statuses from the program itself. The skills in
  `plugin/skills/*/SKILL.md` are made from the same sections: do not edit
  them by hand. After changing the guide, a command or an exit status,
  write them again with
  `TERMX_UPDATE_SKILLS=1 cargo test -p termx-cli skills`; a test fails while
  they differ from what the program makes. The installer
  (`crates/termx-claude`) embeds them, so an upgrade of termx rewrites the
  installed copies.
- **A new operation of the socket** is added to `Op` in
  `crates/termx-protocol/src/lib.rs`, with the version that has it in
  `Op::version` and `Op::names`, its result in `control.rs`, and its rules
  in [docs/protocol.md](docs/protocol.md). Clients send each request in the
  oldest version that has it.
- **A new crate** goes in `crates/`. It is picked up by the workspace
  automatically. Inherit the shared metadata and lints with
  `version.workspace = true` (and so on) and `[lints] workspace = true`.

## Checks

Continuous integration runs the following on Linux, macOS and Windows. Run
them locally before opening a pull request:

```sh
pnpm build                                              # the Tauri crate embeds the frontend
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm lint
pnpm typecheck
pnpm test
```

`pnpm format` formats everything Prettier covers, and `cargo fmt --all`
formats the Rust code.

Continuous integration also runs the [end-to-end tests](#end-to-end-tests) on
the three platforms, and the [licence checks](#dependencies-and-licences).

## Dependencies and licences

termx is MIT, and every dependency that ends up in what we ship must allow
that: the Rust crates compiled into the desktop application and `termx-cli`,
and the npm packages bundled into the frontend (the `dependencies` of
`apps/desktop`). Development tools are not checked.

The allowed licences are permissive ones: MIT, Apache-2.0 (also with the
LLVM exception), BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, BSL-1.0,
CC0-1.0 and Unicode-3.0 for crates, and MIT, Apache-2.0, BSD-2-Clause,
BSD-3-Clause, ISC, Zlib, 0BSD, CC0-1.0, Unlicense and BlueOak-1.0.0 for npm
packages. Crates may also be MPL-2.0: its copyleft only covers the files of
the crate itself, which we use unmodified. A dependency under a choice of
licences passes when one of them is allowed. Nothing copyleft beyond that
(GPL, LGPL, AGPL, EUPL, SSPL and so on), and nothing without a licence.

Fonts are the exception: the frontend bundles Inter and JetBrains Mono for
Windows and Linux, under the SIL Open Font License 1.1, which allows them to
ship with MIT software. Their files are copied into
`apps/desktop/src/assets/fonts`, each folder with its `OFL.txt`, rather
than installed from npm, and `pnpm notices` adds them to
THIRD_PARTY_NOTICES.md (the `FONTS` list in
[scripts/notices.mjs](scripts/notices.mjs)).

The [Licenses workflow](.github/workflows/licenses.yml) checks this on every
pull request, on Linux:

- `cargo deny check` reads [deny.toml](deny.toml): the licences of the
  crates, for the four targets we release for, plus security advisories,
  crates that are unmaintained or unsound, and crates that do not come from
  crates.io.
- `pnpm licenses:check` ([scripts/npm-licenses.mjs](scripts/npm-licenses.mjs))
  checks the npm packages.
- `pnpm notices --check` fails if
  [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) is not up to date.

`scripts/promo`, which makes the promo videos with Remotion, is a pnpm
project of its own outside the workspace: nothing of it is shipped, and
Remotion's licence (free for individuals and small teams, not open source)
is not one we allow in what we ship. See its README.

THIRD_PARTY_NOTICES.md lists every third-party crate and npm package we ship,
with its licence and its licence and copyright texts, and is shipped with
the application. It is generated: after adding, removing or updating a
dependency (any change to `Cargo.lock` or `pnpm-lock.yaml` can change it),
write it again and commit it with the change:

```sh
cargo install cargo-about --locked --version 0.9.3   # once
pnpm install
pnpm notices
```

[scripts/notices.mjs](scripts/notices.mjs) runs cargo-about (configured in
[about.toml](about.toml)) offline, so the texts come from the crates
themselves. Use the version of cargo-about that the workflow pins, or the
file may come out differently. To run cargo-deny locally, install it the
same way (`cargo install cargo-deny --locked --version 0.22.2`) and run
`cargo deny check`.

When a check fails:

- **A licence that is not allowed.** Look for another crate or package, or
  an older version under an allowed licence. If the licence is permissive
  and simply not listed yet, add it to `allow` in deny.toml and to
  `accepted` in about.toml (for a crate) or to `ALLOWED` in
  scripts/npm-licenses.mjs (for an npm package), and explain why in the pull
  request. A crate whose licence cargo-deny cannot read gets a `clarify`
  entry in deny.toml, and one in about.toml if cargo-about cannot read it
  either (see ring there).
- **An advisory.** Update the crate if a fixed version exists
  (`cargo update -p <crate>`). If it comes through a dependency we cannot
  change yet (Tauri's GTK 3 stack on Linux, for example), add its ID to
  `ignore` in deny.toml with the reason, and remove it once the crate is
  gone.
- **A source.** Dependencies come from crates.io only, not from Git or other
  registries.
- **THIRD_PARTY_NOTICES.md is not up to date.** Run `pnpm notices` and
  commit the result.

## End-to-end tests

The tests in `e2e/` start the real application and use it: a real webview,
the real xterm.js, a real shell in a real PTY. They catch what the unit tests
cannot, because those replace xterm.js and the Rust side with stand-ins: keys
that send the wrong bytes, a terminal that stays blank, a resize that never
reaches the program, a shell that survives the application.

### Running them

```sh
pnpm e2e:build   # the frontend, then a debug build with the `e2e` feature
pnpm e2e         # every test
pnpm e2e specs/keys.e2e.ts          # one file
pnpm e2e -t "Shift+Enter"           # the tests whose name matches
```

`pnpm e2e:build` again after changing the application; the tests themselves
need no build.

- **macOS**: nothing else to install.
- **Windows**: nothing else to install. The WebView2 runtime is part of
  Windows 10 and 11. `pnpm e2e` goes through Windows PowerShell once, to give
  the suite the default handling of Ctrl+C whatever started it (see
  `e2e/run.mjs`).
- **Linux**: a display is needed. On a desktop, run the commands as they
  are. Without one (a server, a container), run the suite under a virtual
  display: install `xvfb` and use
  `xvfb-run --auto-servernum --server-args="-screen 0 1920x1080x24" pnpm e2e`.
  CI does that, and also takes a picture of that display with `import`, from
  ImageMagick, to check that the terminal is drawn on it; outside CI that one
  check is left out and ImageMagick is not needed.

Each test file opens a window of termx for a few seconds, about a minute in
all. **The window takes the keyboard focus**: what you type meanwhile lands
in the terminal under test, which loses you those keys and can fail the test.
Leave the keyboard alone while the suite runs.

The tests never touch your files or your shell configuration: every
application they start gets an empty home directory, which also holds its
state directory (`TERMX_STATE_DIR`) and, on Windows, the profile of WebView2
(`WEBVIEW2_USER_DATA_FOLDER`), its own log directory, none of the `TERMX_*`
variables of your environment, and a shell that reads no profile
(`bash --noprofile --norc`, or `cmd.exe /D` on Windows). The home directory
is deleted afterwards, also when the application failed to start. One test overwrites the system clipboard; it only
runs in CI, or with `TERMX_E2E_CLIPBOARD=1`.

When a test fails, look in `e2e/artifacts/<name of the run>/`: `failures/`
has what the terminal showed, its state and a screenshot for each failed
test; `app-output.log` and `logs/` have what the application printed and
logged. CI uploads the same directory as an artifact of the failed job.

### How they work

`pnpm e2e:build` compiles the application with the cargo feature `e2e`
(`apps/desktop/src-tauri/src/e2e.rs`). That feature, and nothing else, adds:

- a WebDriver server inside the application, the
  [embedded server](https://webdriver.io/docs/desktop-testing/tauri) of the
  WebdriverIO Tauri service. It is used on the three platforms so that there
  is one harness: macOS has no WebDriver for its webview, which rules out
  `tauri-driver` there. It only listens when `TAURI_WEBDRIVER_PORT` is set,
  and only on the loopback interface (`127.0.0.1`);
- `TERMX_E2E_SHELL`, which names the program the terminals run instead of
  your login shell;
- a marker that makes the frontend expose its terminals, so that a test can
  read the buffer of xterm.js (`apps/desktop/src/test/e2eHook.ts`).

None of this can ship. The feature is off by default, and it is a compile
error in a build without debug assertions, which a release is, in any
profile that inherits from `release`, and in any build that does not set
`TERMX_ALLOW_E2E=1`, which only `pnpm e2e:build` (`e2e/build.mjs`) and the
End-to-end workflow do; that workflow checks the three refusals. Without
the marker the frontend exposes nothing. The capabilities and the
content security policy of the application are the same with and without the
feature. Keep it that way: a hook for the tests goes behind the feature, in
`e2e.rs`.

**The WebDriver server has no authentication**, and does not check the
`Host` header of a request; the plugin offers no setting for either, nor
for the address it listens on. While the suite runs, any process of your
user, or of another user of the machine, can drive the application under
test, which runs a shell: that is anything you could do in a terminal. A web
page open in your browser could too, through DNS rebinding (a name of its
own that it makes resolve to `127.0.0.1`), if it found the port, which is
chosen at random for each start and open for a few seconds. The application
under test has an empty home directory, but its shell can reach your files.
Do not run the suite on a machine you share, and close untrusted pages
while it runs if that matters to you. Release builds are not affected: they
cannot contain the server.

**Keys are not physical key presses.** No tool can press keys in the webview
of the three platforms, so the suite delivers `KeyboardEvent`s to the
terminal, described as the webview describes the real key (`key`, `code`,
`keyCode`, which of the two Option keys). That tests everything from the key
handler of termx to the program in the terminal, and not the webview turning
a physical key into that event. Pastes are `paste` events, for the same
reason.

### Writing one

A test file starts one application for all its tests with `useApp`, and
uses its terminal:

```ts
import { describe, it } from "vitest";

import { useApp } from "../src/fixture.ts";

describe("typing in the terminal", () => {
  const fixture = useApp("typing"); // also the name of the artifacts directory

  it("runs a typed command and shows its output", async () => {
    const { terminal } = fixture;
    const token = terminal.token();

    await terminal.submit(`echo ${token}`); // types it, then Enter

    await terminal.waitForExactLine(token); // read from the buffer of xterm.js
  });
});
```

The rules that keep the suite deterministic:

- **Wait on a condition, never for a fixed time.** `waitForExactLine`,
  `waitForLine`, `waitForState` and `waitFor` check until the condition holds
  or the time is up, and say what the terminal showed when it is.
- **Never repeat a test.** A test that fails once in a while is a failing
  test: find out why. The only thing that is repeated is a start of the
  application whose WebDriver server lost its port to another process, at
  most once per run of the suite; a second one fails the test, and CI
  annotates every one. An application that exits while it starts is a
  failure, never repeated, with what it printed attached. When a terminal
  does not get to its prompt, the failure also describes the page
  (`startup-diagnostics.json` in the directory of the run): visibility,
  focus, status of the session, what the buffer of xterm.js holds.
- **Tell your output apart with a token.** The tests of a file share a
  terminal, and the command line you type is on screen too. Wait for a line
  that _is_ `terminal.token()`, not for one that contains a fixed word.
- **Type what both shells understand.** The same test runs under bash and
  under `cmd.exe`: `echo`, `exit 3` and little else. For anything more, add a
  command to `e2e/helpers/helper.mjs` and start it with
  `terminal.startHelper`. `terminal.startRaw()` starts the one that prints
  the bytes it receives, which is how keys and pastes are checked.
- **Assert on text and state, not on pixels.** `terminal.lines()` and
  `terminal.state()` read xterm.js. The one test that looks at pixels
  (`specs/launch.e2e.ts`) only counts those that are not the background,
  with a tolerance, and compares no image.
- Code that runs in the page lives in `e2e/src/page.ts`. It is sent to the
  webview as text, so it cannot use anything from outside its function.
- A test that only makes sense on one platform says so:
  `it.runIf(process.platform === "darwin")`.

If a test shows a bug in the application that is not fixed in the same pull
request, keep the test and mark it `it.fails`, with a comment that says what
is wrong and links to where it is explained. Do not skip it and do not weaken
it: the test starts failing when the bug is fixed, which is the reminder to
remove the mark. Check everything up to the bug in a test of its own, before
the one marked: in a test marked `it.fails`, any failure passes, a timeout or
a helper that never started included.

## Code style

- Code, comments, documentation and commit messages are written in English.
- Rust code is formatted with rustfmt and must pass clippy without warnings.
- TypeScript is compiled in strict mode, linted with ESLint and formatted
  with Prettier.
- New behaviour comes with tests: Rust unit tests next to the code, and
  Vitest tests next to the frontend modules (`*.test.ts` or `*.test.tsx`).
  Behaviour that only shows in the running application (keys, rendering, the
  life of the shell) also gets an [end-to-end test](#end-to-end-tests).

## Logging conventions

termx writes a log file on the user's machine, which users attach to bug
reports. [docs/logging.md](docs/logging.md) describes it from the user's side;
this section is what to do in the code.

### What must never be logged

The log is shared in public issues. These rules have no exceptions, at any
level, including `debug` and `trace`:

- **No terminal output**: nothing read from a PTY, in whole or in part.
- **No keystrokes or input**: nothing written to a PTY, no clipboard content.
- **No environment variable values.** Names are fine.
- **No file contents.**
- **No command lines**: not the command of a background session, not the
  arguments of any program. The path of the program is fine.
- **No user or machine identifiers**: user name, host name, addresses.

Log sizes, counts, identifiers, durations, exit codes and error kinds instead:
`bytes = chunk.len()`, never `chunk`.

Nothing in the logger can recognise such data, so these rules are enforced by
review. Treat a logging call that takes a value from a PTY, from the
environment or from a file as a bug.

What the logger does on its own, to every message and text field:

- It replaces the home directory with `~` and the name in any other
  home-shaped path (`/Users/x`, `/home/x`, `C:\Users\x`) with `<user>`. So
  paths are safe to log.
- Best effort, it replaces the bare user name with `<user>` and anything
  shaped like a token, a password or a key with `<redacted>`. Do not rely on
  it: it is the last line of defence, not a licence to log request headers.

For a path that leaves the application some other way (an error returned to
the interface, a file you write), use `termx_core::diagnostics::redact::path`.
Keep [docs/logging.md](docs/logging.md#privacy) accurate when you change any of
this: it tells users exactly what is guaranteed and what is best effort.

### In Rust

Use the `tracing` macros, re-exported as `termx_core::diagnostics::tracing`.
Do not use `println!`, `eprintln!` or the `log` crate. Put details in fields
instead of formatting them into the message, and keep the message a constant,
lower-case phrase:

```rust
use termx_core::diagnostics::tracing::{debug, error, info, warn};

info!(session_id, shell = %shell.display(), "session started");
error!(session_id, error = %source, "could not resize the terminal");
```

| Macro    | Use it for                                                               |
| -------- | ------------------------------------------------------------------------ |
| `error!` | An operation failed and the user is affected.                            |
| `warn!`  | Something unexpected that termx recovered from, such as a fallback.      |
| `info!`  | Lifecycle events that happen a few times per run: start, session opened. |
| `debug!` | Details for investigating a problem. Off by default.                     |
| `trace!` | Very frequent events, such as one per chunk read. Off by default.        |

Log an error once, where it is handled, not at every level it passes through.
Panics are recorded automatically by the panic hook.

`warn!` and `error!` return once the record is written (or after 100 ms if the
disk does not answer), so that the record survives a crash right after it.
That costs tens of microseconds: fine for things that go wrong, not for a hot
loop. Repeats from the same line with the same message, numbers aside, are
written 5 times per 10 seconds and then counted, so put what varies in fields
or numbers and keep the words of the message constant. `info!` and lower are
queued and cost almost nothing, but can be dropped under extreme load.

To make a panic record say what was going on, run the code inside
`termx_core::diagnostics::with_panic_context("key", value, || ...)`.

A Tauri command that can fail or panic returns `CommandResult` and runs its
body inside `logged` (`logged_async` for an `async fn`). The wrapper writes one
`ERROR` record with the command name, gives the frontend a `CommandError`, and
turns a panic into an error (the panic record then names the command):

```rust
use super::error::{CommandResult, logged};

#[tauri::command]
pub fn rename_session(id: u32, title: String) -> CommandResult<()> {
    logged("rename_session", || sessions::rename(id, &title))
}
```

The `CommandError` the frontend receives has a `kind` it can act on
(`notFound`, `folderMissing`, `sessionRunning`, ...; see `ErrorKind` in
`commands/error.rs`). It comes from the error the body returns: the error
types of `termx-core` choose theirs, a plain message is `internal`, and a
body that knows better returns `Failure::new(ErrorKind::..., message)`.
Add a kind to `ErrorKind`, to `CommandErrorKind` in `lib/ipc.ts` and to the
contract together.

A panic must never escape a command: in a synchronous command it unwinds into
the platform's event loop and can abort the application, and in an
asynchronous one it leaves the promise in the frontend pending forever. Only a
command whose body cannot fail or panic may skip the wrapper.

Commands must not take a file system path to write to from the frontend. The
webview is less trusted than the Rust side: choose the location in Rust.

Run the app with `TERMX_LOG=debug` to see the more verbose levels. Debug
builds also print the records to stderr. In tests, build a logger with
`Diagnostics::build` and run the code under `tracing::dispatcher::with_default`
to assert on what was written.

### In the frontend

- Call commands through the wrappers in `src/lib/ipc.ts`. They use `call`,
  which logs a failed call once.
- Uncaught errors, unhandled rejections and rendering errors are logged
  automatically. For an error you catch and handle yourself, call
  `reportError("where-it-happened", error)` from `src/lib/errorReporting.ts`
  if it is worth knowing about.
- Throw `Error` objects. For anything else that is thrown or rejected, only
  the type, the number of keys and the names of plainly field-like keys are
  logged, never a value
  (`src/lib/logSafe.ts`). Put what must be known in the message of the error,
  and nothing that must not be logged.
- `console.log` and friends do not reach the log file.
- The same privacy rules apply to everything passed to these functions.

## Changelog and commits

termx has one version for the whole repository. The changelog and the version
bumps are produced by [Knope](https://knope.tech) from small Markdown _change
files_ that are added together with each change.

### Commit messages and pull request titles

Commit messages and pull request titles follow
[Conventional Commits](https://www.conventionalcommits.org) and are written in
English:

```text
<type>(<optional scope>): <description>
```

```text
feat(desktop): add a sidebar listing the open sessions
fix(core): keep the shell alive when the window is resized
docs: explain how to build on Fedora
refactor(core)!: rename the session identifier type
```

- The allowed types are `feat`, `fix`, `perf`, `docs`, `refactor`, `test`,
  `build`, `ci`, `chore`, `style` and `revert`.
- The scope is optional. Use the part of the project the change touches, such
  as `core`, `desktop` or `plugin`.
- Start the description in lower case and do not end it with a full stop.
- Keep the whole first line at 100 characters or fewer.
- Mark a breaking change with `!` before the colon.

Continuous integration checks the pull request title and every commit of the
pull request against these rules, so the history of `main` stays conventional
whether a pull request is squashed (the title becomes the commit message),
rebased or merged.

To revert a change, `git revert` is fine: its default `Revert "..."` commit
message is accepted. The pull request title is not, so change the title that
GitHub suggests to the `revert` type followed by the description of the
reverted change, for example `revert: add a sidebar listing the open sessions`.

To check your commits locally before pushing:

```sh
pnpm dlx --package @commitlint/cli --package @commitlint/config-conventional commitlint --from origin/main
```

### Change files

A pull request that changes what users see adds a change file in
`.changeset/`. Install Knope once, using one of the options from its
[installation guide](https://knope.tech/installation/):

```sh
brew install knope-dev/tap/knope   # macOS and Linux
choco install knope                # Windows
cargo install knope --locked       # any platform, builds from source
```

Then, from the repository root, run:

```sh
knope document-change
```

(`pnpm change` does the same.) Knope asks for the kind of change and a short
summary, and writes a file such as `.changeset/add_session_sidebar.md`:

```markdown
---
default: minor
---

# Add a session sidebar

The open sessions are now listed in a sidebar. Click a session to switch to
it.
```

- The value after `default:` is `major` for a breaking change, `minor` for a
  new feature and `patch` for a fix. `default` is the name Knope gives to the
  only package of this repository.
- The heading is the changelog entry. Write it for users, not for developers.
- Everything below the heading is optional detail. Edit the file freely, or
  write it by hand instead of using the command.
- Commit the file with the change it describes. Add more than one file when a
  pull request contains several independent changes.
- `.changeset/` holds change files only. Continuous integration rejects any
  other file there, and any change file without this front matter and a
  heading.
- Do not delete change files: the release does that. The exception is a
  `revert` pull request, which deletes the change file of the change it
  reverts if that change has not been released yet. If it has been released,
  add a new change file describing the revert instead.

While the version is below 1.0.0, Knope bumps one position lower than the
change type says: breaking changes bump the minor version, and features and
fixes bump the patch version.

### When a change file is not needed

Changes that users cannot notice need no change file: documentation, tests,
refactors, continuous integration, build tooling and other chores.

Continuous integration decides from the type in the pull request title:

| Pull request title                                               | Change file  |
| ---------------------------------------------------------------- | ------------ |
| `feat`, `fix`, `perf`, or any type marked as breaking with `!`   | Required     |
| `docs`, `refactor`, `test`, `build`, `ci`, `chore`, `style`, ... | Not required |

If a `feat`, `fix` or `perf` pull request really has nothing to tell users, a
maintainer can add the `no-changelog` label to skip the check. Adding a change
file to any other type of pull request is always allowed.

### Cutting a release

Releases are cut by a maintainer with the
[Release workflow](.github/workflows/release.yml), which only runs when
started by hand:

1. Preview the release locally with `pnpm release:dry-run` (or
   `knope prepare-release --dry-run`), or run the workflow with **dry-run**
   ticked. Nothing is changed.
2. Start the workflow on `main` from the Actions tab, or with:

   ```sh
   gh workflow run release.yml
   gh workflow run release.yml -f version=0.1.0   # choose the version yourself
   ```

The workflow then:

1. Moves the contents of the change files into a new section of
   [CHANGELOG.md](CHANGELOG.md) and deletes them.
2. Sets the new version in `Cargo.toml`, `Cargo.lock`, `package.json` and
   `apps/desktop/package.json`. Tauri reads the application version from
   `Cargo.toml`.
3. Pushes that as a `chore: release <version>` commit to `main`.
4. Builds the installers from that commit on macOS, Windows and Linux,
   checks them, and signs the updater artefacts.
5. Tags the commit `v<version>` and publishes a GitHub Release with the new
   changelog section as its notes, the installers, `latest.json` (what the
   updater reads) and `SHA256SUMS.txt`.

[docs/releasing.md](docs/releasing.md) is the maintainers' guide: the
secrets the release needs, the installers dry-run, what the checks of the
installers assert, and how to recover a failed release.

Things to know:

- **Nothing to release.** The workflow stops with an error when `.changeset/`
  has no change files, also when a version is given.
- **Recovering from a failed run.** If the workflow fails after the release
  commit was pushed (step 3) but before the tag and the GitHub Release exist
  (a failed installer build, for example), start the workflow again or
  re-run the failed jobs. A new run notices that
  the version in `Cargo.toml` has a changelog section but no tag, skips
  steps 1 to 3, and tags the original release commit, even if other pull
  requests were merged in the meantime. Their change files stay for the next
  release.
- **The release commit is not checked by CI.** It is pushed with the
  workflow's `GITHUB_TOKEN`, and GitHub does not start workflows for such
  pushes. The commit only changes versions and the changelog, and the workflow
  verifies `Cargo.lock` with `cargo metadata --locked` before pushing. The
  installers are built from it, so a release whose commit does not build
  fails before anything is tagged.
- **Branch protection.** The workflow pushes directly to `main`. If `main` is
  later protected against direct pushes, the push will be rejected: the
  workflow then has to push through an identity that is allowed to bypass the
  protection, or open a release pull request instead.

When you add a crate to the workspace, also add it to `versioned_files` in
[knope.toml](knope.toml) so that its `Cargo.lock` entry is bumped on release.

## License

By contributing, you agree that your contributions are licensed under the
[MIT License](LICENSE).
