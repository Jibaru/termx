---
default: patch
---

# Ask macOS before sending notifications, and say when they are off

termx now asks macOS whether it may show notifications when you install
the Claude Code integration, or before its first notification, and checks
again before each one, so turning them back on works at once. When
notifications are turned off for termx, the bottom of the sidebar says so
and opens System Settings. **Send test notification** there checks that
they arrive.
