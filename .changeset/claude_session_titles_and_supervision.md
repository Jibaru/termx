---
default: minor
---

# Claude titles its session, and can watch other sessions

Claude Code now gives its session a short title for the task it works on,
three to seven words such as "Fix login redirect bug", shown in the
sidebar. It only ever titles the session it runs in, and never replaces a
name you gave a session. Turn it off with **Claude titles its session**
(`claude.auto_title`) in Settings.

Claude can also read what another session of the same project shows and
wait for it: until a dev server prints that it is listening, or until
another Claude Code is done (the MCP tools `read_session` and
`wait_for_session`, and `termx session read` and `termx session wait`).
**Sessions Claude may read** (`mcp.read_scope`) opens every session.

Typing into another session (`send_to_session`, `termx session send`) is
off. Only you can turn it on, with **Allow typing into other sessions**
(`mcp.allow_send`); even then termx shows you the session and the exact
text, and types nothing unless you choose **Allow** within a minute. A
change to `mcp.*` made in `config.toml` outside Settings waits for you to
confirm it in the window.
