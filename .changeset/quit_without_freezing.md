---
default: patch
---

# Quitting no longer freezes the window

Quitting termx with sessions running froze the window after you confirmed:
termx ended the sessions, saved the workspace and wrote out its log while
the window stayed on screen, and stopped responding until all of it was done.
That could take several seconds, and longer when a program ignored the
signal to end.

Now the window goes away as soon as you confirm. The rest happens in the
background, and termx exits within five seconds whatever happens:

- Programs that ignore the signal to end are killed after three seconds at
  most, even if `sessions.kill_grace_ms` is longer.
- A request from the `termx` command or a Claude Code hook that is still
  being handled no longer keeps termx from exiting, and Claude Code still
  hears that its sessions ended.
- Starting termx again right after quitting brings your sessions back
  instead of opening an empty window that saves nothing. On macOS, clicking
  its icon in the Dock while it is still quitting starts it again once it
  has quit.
- An update you chose to install on quit is installed once everything is
  saved, and is never cut short.

The same applies to quitting without being asked, such as when the Mac logs
out, restarts or shuts down. As before, no shell is left running and the
sessions come back, not running, the next time termx starts.
