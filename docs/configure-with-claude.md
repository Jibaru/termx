# Configuring termx with Claude

Once the [Claude Code integration](claude-code.md) is installed, any Claude
Code session running in termx can change termx for you: ask it to "make the
font bigger", "use a light theme", "bind Cmd+Shift+X to clear the terminal"
or "turn off done notifications". **Configure** (Configure termx with
Claude), next to "Claude Code" at the bottom of the sidebar, opens a Claude Code session named "Configure termx"
in the folder of the configuration (or shows the one already open) for
exactly that.

Every change goes through termx: it is checked against the schema of the
configuration before anything is written, applied at once, and Claude is
told what changed so that it can tell you and offer to put it back. termx
keeps the comments and order of your `config.toml`.

The integration gives Claude three things, all inside termx's own plugin:

- the **`termx-config` skill**, which explains how termx is configured and
  how to change it safely, and the **`termx-sessions` skill**, which tells
  Claude to title its session after its task and how to keep an eye on
  other sessions (see [Titles and other sessions](claude-code.md#titles-and-other-sessions));
- the **`termx` MCP server**, whose tools are listed below;
- the **`termx` command**, on the `PATH` of Claude's Bash tool.

## What Claude Code asks you

Claude Code starts the MCP server of an enabled plugin by itself, without a
separate approval. Whether you are asked before a tool runs depends on your
permission mode: in auto mode (the default since Claude Code 2.1.283) its
classifier reviews each call; in Manual mode it asks you, and you can allow
a tool for good from the prompt or with `/permissions`, where the tools are
named `mcp__plugin_termx_termx__<tool>`. termx adds no permission rules to
your settings. The skill lets Claude read the configuration, themes and key
bindings without asking during the turn it is used in; changing anything
follows your permission mode.

To turn the server off without removing the integration, toggle
`plugin:termx:termx` off in `/mcp`.

## What Claude cannot change

Claude, and any program in a terminal of termx, can open a shell or a
Claude Code session in a folder, but never a command: termx would run it
itself, outside the sandbox and the permissions of Claude Code. Starting a
program (a background command) needs you, from the window; asked by a
program it is refused with `requiresUser`.

Some settings can only be changed by you, in Settings or in `config.toml`:
`shell.*` and `editor.*` (they choose the programs termx runs: changed by a
program in a terminal, or by Claude steered by something it read, they
could make termx start anything in every new session), `version` (the
format of the file), `log.*` (what termx records), `updates.*` (whether
termx learns of the releases that fix it) and `mcp.*` (whether Claude may
type into other sessions). termx refuses them
whenever a program asks (the MCP tools, the `termx` command, also when it
writes the file directly while termx is not running), and tells Claude to
ask you instead. Claude can still read them.

## The `termx` command

Inside a terminal of termx (and in Claude's Bash tool):

| Command                                                              | What it does                                                                                         |
| -------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| `termx config get [key]`                                             | The configuration in effect, or one key or table of it.                                              |
| `termx config set <key> <value> [--dry-run]`                         | Changes a key; the value is JSON when it reads as JSON (`16`, `true`), text otherwise.               |
| `termx config unset <key> [--dry-run]`                               | Removes a key from the file: its default again.                                                      |
| `termx config path`                                                  | The path of `config.toml`.                                                                           |
| `termx config validate [file]`                                       | Checks a file (the one in use by default).                                                           |
| `termx config schema`                                                | The JSON Schema of `config.toml`.                                                                    |
| `termx theme list`                                                   | The themes; the current one is marked with `*`.                                                      |
| `termx theme preview <name> [--seconds N]`                           | Shows a theme for a while without saving it.                                                         |
| `termx theme keep` / `termx theme revert`                            | Saves the theme previewed, or goes back now.                                                         |
| `termx theme set <name>`                                             | Saves a theme.                                                                                       |
| `termx keys list`                                                    | Actions, their keys, and the reserved keys.                                                          |
| `termx keys set <action> <chord>` / `termx keys reset <action>`      | Binds a chord (`cmd+shift+t`, `none`), or gives the default back.                                    |
| `termx session list`                                                 | Sessions: identifier, kind, state, title, folder.                                                    |
| `termx session new [--kind claude\|shell] [--cwd DIR] [--name NAME]` | Opens a session and shows it.                                                                        |
| `termx session rename [title]`                                       | Titles this session after its task (a few words); without a title, removes it.                       |
| `termx session read <id> [--lines N]`                                | What a session shows, as plain text: its screen and up to N lines above it (at most 500).            |
| `termx session wait <id> [--state S] [--pattern RE] [--timeout SEC]` | Waits for an agent state, any change, or a new line that matches; exit status 1 when time runs out.  |
| `termx session send <id> [text] [--key K]...`                        | Types into another session once you allow it in termx; off unless `mcp.allow_send` is on.            |
| `termx open <path[:line[:column]]>`                                  | Shows a file in the preview pane, next to this session.                                              |
| `termx notify <title> [body]`                                        | A notification of the system, titled `termx · <session>:`; 2 at once per session, then one a minute. |

`--json` prints JSON for programs (errors as `{"error": {"kind",
"message", "details"}}`), and `--help` works on every command.

| Exit status | Meaning                                                                 |
| ----------- | ----------------------------------------------------------------------- |
| 0           | Done.                                                                   |
| 1           | termx refused it or it failed (a theme that does not exist).            |
| 2           | Wrong arguments.                                                        |
| 3           | Not inside termx, or termx cannot be reached.                           |
| 4           | The configuration would not be valid: nothing was written.              |
| 5           | Asked too often (notifications, titles, sends).                         |
| 6           | A setting only you can change, in Settings, or a session you named.     |
| 7           | The session named matches none, or several (the candidates are listed). |
| 8           | You were asked, and said no or did not answer.                          |
| 130         | Interrupted with Ctrl+C.                                                |

**Outside termx** there is no window to talk to, and nothing outside termx
may drive it. The configuration commands then work on `config.toml` (in
`$TERMX_CONFIG_DIR`, else the configuration folder of termx) directly,
through the same checks and as the same kind of caller as inside termx, so
the settings only you can change are refused there too; a running termx
picks the change up when it reloads the file. The other commands explain
that they need termx and exit with 3.

`termx open` shows a file the way a link the session printed is shown: the
path is looked for in the folders of the session, network places are
refused, and the file opens in the preview pane at its line. A file outside
the project or home (or a secret such as `~/.ssh`) is not shown: as for a
path printed in the terminal, termx shows it only when you click it.

The command is the program `termx-cli`, which termx ships next to itself;
the plugin's `bin/termx` runs its copy of it.

## The MCP tools

| Tool                | What it does                                                                                       |
| ------------------- | -------------------------------------------------------------------------------------------------- |
| `get_config`        | The configuration in effect, or a key or table, and the file's problems.                           |
| `get_config_schema` | The JSON Schema of `config.toml`.                                                                  |
| `set_config`        | Changes keys, all or none, after validation; returns before and after. `dry_run` checks only.      |
| `list_themes`       | The themes, their appearance, the current one.                                                     |
| `preview_theme`     | Shows a theme for up to 120 s without saving it.                                                   |
| `end_theme_preview` | Saves the previewed theme (`keep: true`) or goes back.                                             |
| `set_theme`         | Saves a theme.                                                                                     |
| `list_keybindings`  | Actions, keys, defaults and reserved keys.                                                         |
| `set_keybinding`    | Binds a key to an action, or the default back (`key: null`).                                       |
| `list_sessions`     | The sessions, without anything they printed; `userNamed` says which ones you named.                |
| `rename_session`    | Titles this session after its task (3 to 7 words); never another, never over your name.            |
| `read_session`      | What another session of the project shows, as plain text: screen and up to 500 lines above.        |
| `whoami`            | Says which session Claude runs in, as termx finds it, and what you allow tools to do.              |
| `inspect_session`   | Shows one session without what it printed: its agent, its program's status, its exit code.         |
| `wait_for_session`  | Waits (at most 10 min) for an agent state, any change, a new line matching a pattern, or the exit. |
| `send_to_session`   | Types into another session; off by default, and each send waits for your Allow.                    |
| `skill_status`      | Says whether the termx plugin of Claude Code is installed and current; changes nothing.            |
| `open_session`      | Opens a Claude Code or shell session in a folder; never a command (that needs you, in termx).      |
| `open_preview`      | Shows a file in the preview pane; nothing of it is returned.                                       |
| `notify`            | A notification of the system, rate limited.                                                        |

The server speaks MCP over standard input and output, with the
`initialize` handshake (versions 2024-11-05 to 2025-11-25) and with
per-request metadata (2026-07-28). Tool calls run side by side, up to
eight at once (more are answered as busy), so a long wait holds up no
other tool; `notifications/cancelled` stops a call, closes its request to
termx and sends no answer. Outside termx its tools are listed but
each answers that it only works inside termx. Only `read_session` and
`wait_for_session` return what a terminal printed, marked as data for
Claude; no tool returns the content of a file or a secret.

They all use the [socket protocol](protocol.md), version 3 (version 2
for what it already had). The `termx` command is described in
[cli.md](cli.md).
