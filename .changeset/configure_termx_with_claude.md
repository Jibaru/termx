---
default: minor
---

# Configure termx by asking Claude

Any Claude Code session running in termx can now change termx for you:
ask it to make the font bigger, use a light theme, bind a key or turn off
"done" notifications. **Configure termx with Claude**, at the bottom of the
sidebar, opens a Claude Code session for it.

- The termx plugin for Claude Code gains a skill that explains how termx is
  configured, an MCP server whose tools read and change the configuration,
  preview themes, change key bindings, list sessions and open a shell or Claude Code session, show a file
  and notify, and a `termx` command for scripts and for Claude's Bash tool
  (`termx config set font.size 16`, `termx theme list`, `--json`).
- Every change is validated before anything is written, and Claude is told
  what changed, so it can tell you and offer to put it back.
- These only work from inside termx. termx updates an installed plugin by
  itself; your Claude Code settings are not changed again.
