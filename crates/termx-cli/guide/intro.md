# termx for coding agents

termx is the terminal emulator this session runs in. Its sidebar lists
every session (Claude Code, shells, background commands), grouped by
project. A program running in a termx terminal can talk to the termx
window through the `termx` command (on the `PATH` of Claude Code's Bash
tool when the termx plugin is installed) and, inside Claude Code, through
the MCP tools of the plugin (`mcp__plugin_termx_termx__*`). Both go
through the same checks in termx: neither can do more than the other.

Everything below only works inside a termx terminal. Outside termx the
commands exit with status {{exit_outside}} and the tools say so; `termx config` and
`termx skill` still work on the files of this user.

Add `--json` to any command for one JSON document on standard output (one
per line for `termx events`). Errors are
`{"error": {"kind", "message", "details"}}`, and the exit status tells what
happened.
