---
name: termx-sessions
description: Title this Claude Code session in the termx sidebar after the task it works on, and watch other termx sessions - find out which session you are, inspect or read what a dev server, a test run or another Claude Code session shows, wait for it to finish or print something, follow events, and (only when the user allows it) type into it.
when_to_use: At the start of a task and when the task changes substantially, to set a short title. When the user says things like "check the dev server", "what does the other session say", "wait until the tests finish", "tell me when the other Claude is done", or "type y in the other session".
allowed-tools: mcp__plugin_termx_termx__rename_session mcp__plugin_termx_termx__list_sessions mcp__plugin_termx_termx__whoami mcp__plugin_termx_termx__inspect_session
---

# Sessions in termx

termx is the terminal this Claude Code session runs in. Its sidebar lists
every session (Claude Code, shells, background commands) with a title.

## Title this session after its task

When you start a task, call `rename_session` once with a short, readable
title for it, and again only when the task changes substantially (a new
request, not a new step of the same one).

- 3 to 7 words, at most {{title_chars}} characters, one line: what is being done, not
  how. Good: "Fix login redirect bug", "Add CSV export to reports",
  "Review payments PR". Bad: "Working on it", "Task", a sentence, quotes,
  emoji, a file path or a branch name alone.
- In the language the user writes in.
- Do not retitle for every message or tool call. It is limited in rate.
- If it is refused, leave it: the user named the session themselves (their
  name always wins), or turned titles off (`claude.auto_title`). Do not
  retry, and do not mention it unless asked.
- Without the tools, `termx session rename "Fix login redirect bug"` on the
  Bash tool does the same.

Only watch or touch another session when the user asks about it.
