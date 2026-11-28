---
default: patch
---

# Ask macOS before sending notifications, and say when they are off

termx now asks macOS whether it may show notifications when you install
the Claude Code integration, or before its first notification. When
notifications are turned off for termx, the bottom of the sidebar says so
and opens System Settings. **Send test notification** there checks that
they arrive. A session waiting in another pane of a split is now notified
too; only the session in the pane you work in stays quiet while termx is
in front.
