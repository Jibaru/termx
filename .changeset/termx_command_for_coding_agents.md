---
default: minor
---

# The termx command for coding agents: who am I, inspect, wait for the exit, events

The `termx` command, and the MCP tools of the Claude Code plugin, let a
coding agent work with the other sessions of termx more safely:

- **`termx whoami`** (tool `whoami`) says which session the program runs in,
  as termx finds it from its processes (never from `TERMX_SESSION_ID`), and
  what you allow tools to do.
- **Sessions by name.** Every command that acts on a session takes its
  identifier, the end of it (4 or more hexadecimal digits), its name or task title,
  `self` or `focused`. A name that matches no session, or several, does
  nothing and lists the sessions it could mean.
- **`termx session inspect`** (tool `inspect_session`) shows what a session
  runs, what its agent does, what its program last reported and how it
  ended, without reading anything it printed.
- **`termx session wait --exit`** (`exit` in `wait_for_session`) waits for
  the program of a session to end, and exits with its status.
- **`termx events`** prints a line each time a session of the project is
  created, closed or exits, its agent changes state, it is retitled, or the
  focus moves: metadata only, never output.
- **`termx guide`** prints the guide for coding agents; the skills of the
  plugin are made from it, so they always match the command.
- **`termx skill status`** (tool `skill_status`) says what of the Claude Code
  plugin is installed and whether it is current, part by part.
  **`termx skill setup`** and **`termx skill remove`** install or remove it,
  always after asking you: in the termx window, or on the terminal outside
  termx. There is no option to skip the question.
- Exit statuses are documented in `termx --help`: 7 when a name matches no
  session or several, 8 when you said no, 130 when interrupted.

Nothing here runs a command or types into a session without your Allow. See
`docs/cli.md`.
