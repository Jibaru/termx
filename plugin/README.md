# termx plugin for Claude Code

This plugin tells [termx](https://github.com/Jibaru/termx) what each Claude
Code session it hosts is doing, so that its sidebar can show it: working,
waiting for your permission, waiting for your answer, done. It also lets
Claude change the settings of termx when you ask it to.

termx installs it itself, only after asking you, and can remove it again.
You do not install it by hand.

## What it does

It registers one hook for each of these events of Claude Code:
`SessionStart`, `SessionEnd`, `UserPromptSubmit`, `PreToolUse`,
`PostToolUse`, `PostToolUseFailure`, `PermissionRequest`,
`PermissionDenied`, `Notification`, `Stop`, `StopFailure`, `SubagentStart`,
`SubagentStop`, `Elicitation` and `ElicitationResult`. Each runs
`termx-cli hook`, a small program shipped with termx, without a shell.

- **Outside termx** (another terminal, CI, `claude -p`), the program sees
  none of the variables termx gives its terminals and exits at once,
  without reading anything, printing anything or failing.
- **Inside termx**, it sends termx the name of the event, the identifier of
  the conversation, the notification type, the source or reason of a
  session start or end, whether it ran for a subagent, the process of Claude
  Code, and the name of the tool only for `AskUserQuestion` and
  `ExitPlanMode`. Never the prompt, the input or output of a tool, a
  message, a path or the transcript. It goes over a socket that only your
  user can open, and nowhere else: nothing leaves your machine.

Every hook but `SessionEnd` is asynchronous, so Claude Code never waits for
it, and the program gives up on termx after 300 ms.

## Configuring termx with Claude

- **A skill**, `termx-config` (`skills/termx-config/SKILL.md`), tells Claude
  how termx is configured and how to change it safely: through the tools
  below, validated, explaining each change and offering to undo it.
- **A skill**, `termx-sessions` (`skills/termx-sessions/SKILL.md`), tells
  Claude to give its session a short title for its task, and how to read,
  wait on and (only when you allow it) type into other sessions.
- **An MCP server**, `termx` (`.mcp.json`), runs `termx-cli mcp`. Its tools
  read and change the configuration, list and preview themes, change key
  bindings, list sessions, open a shell or Claude Code session in a folder
  (never a command: starting a program stays yours), show a file in the
  preview pane, send a notification, title this session, read and wait on
  other sessions, and type into one once you allow it (off unless you turn
  it on). They only work inside termx; outside, each says so. Only
  `read_session` and `wait_for_session` return what a terminal printed;
  none returns the content of a file or a secret.
- **The `termx` command** (`bin/termx`), on the `PATH` of Claude's Bash tool
  while the plugin is enabled: `termx config set font.size 16`,
  `termx theme list`, `termx --help`.

Claude Code starts the MCP server of an enabled plugin by itself. Whether
you are asked before a tool runs is up to its permission mode: auto mode
reviews each call, Manual mode asks you. The plugin adds no permission
rules to your settings; the skill only lets Claude read the configuration,
themes and key bindings without asking, during the turn it is used in.

## The files here

`.claude-plugin/plugin.json`, `hooks/hooks.json`, `.mcp.json` and
`bin/termx*` are templates: termx fills in its version (`@VERSION@`) and the
path or name of its copy of `termx-cli` (`@TERMX_CLI@`, `@TERMX_CLI_NAME@`)
when it writes the plugin on your machine. See
`crates/termx-core/src/claude.rs` for where it goes and what changes in
your Claude Code settings.
