---
default: patch
---

# Restart now never installs an update while your workspace is still saving

- On Windows, "Restart now" no longer runs the installer of an update when
  saving your workspace did not finish in time. The update is skipped this
  time, a warning is written to the log, and termx offers it again the next
  time it runs, as it already did when quitting.
- termx started while another instance quits no longer risks reading half
  of the file that says the other one is quitting, which could make it
  start without your sessions.
- If something goes wrong while termx quits (hiding the windows, or one of
  the steps of quitting), it still finishes quitting, and the log says what
  failed instead of saying that quitting ran out of time.
