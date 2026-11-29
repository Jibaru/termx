---
default: patch
---

# A second termx window opens at once, and an update never interrupts a save

- Opening a second instance of termx while another one runs no longer
  takes up to three seconds. termx now waits only for an instance that is
  quitting, so that starting it again right after quitting still brings
  your sessions back.
- An update you chose to install on quit is no longer installed while
  termx may still be saving your workspace, on a disk too slow to finish
  in time. It is skipped this time, a warning is written to the log, and
  termx offers it again the next time it runs.
- Restarting into an update on macOS and Linux no longer risks ending
  termx in the middle of the restart.
- If something goes wrong while termx quits, it still exits instead of
  staying in the background without a window.
- The log now says how long quitting took in all, including installing
  an update.
