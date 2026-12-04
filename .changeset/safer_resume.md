---
default: minor
---

# Resume sessions safely, and say why one is not resumed

A Claude Code session can now be started with launch flags, in the new-session
dialog. Only `--model`, `--fallback-model`, `--permission-mode` (never with
`bypassPermissions`), `--add-dir`, `--disallowedTools` and `--verbose` are used
again when it resumes or restarts: flags that skip permissions, such as
`--dangerously-skip-permissions`, or that may carry a secret, such as
`--mcp-config`, are never replayed, and only their names are kept.

A resume that fails is not tried again on its own: the session says "Resume
failed", shows its conversation, and offers to try resuming anyway or to start
fresh in its folder. A conversation that Claude Code no longer
has is not resumed either. A background command run through `sudo`, `doas` or
the like, and anything started while termx ran as root or as an administrator,
is never started again by termx. The pane of each such session says why it is
not resumed.

The state file is now readable by your user only on Windows too, and a state
file left readable by others by an older termx is made private when termx
starts.
