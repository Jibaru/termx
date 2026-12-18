---
default: minor
---

# See which coding agent runs in each session

Each row of the sidebar names the coding agent that runs in it, in small
text at the end of its title: Claude Code, Codex, Gemini CLI, Copilot,
OpenCode, Crush, Pi, Amp, Aider, Goose or Cursor. The name is also first in
the subtitle of the toolbar, on the second line of the activity inbox and in
the list of the attention island. termx knows it from the hooks of Claude
Code, from what a program says of itself (`OSC 7501`), and on macOS and Linux
from the program in the foreground of a shell session; it never guesses, and
a shell where no agent runs shows nothing. `sidebar.agent` turns it off.
`termx session list` and the `list_sessions` tool say it too (`agentId`).
Settings has an About page, which says that termx is independent of the
makers of these agents.
