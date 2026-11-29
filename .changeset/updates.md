---
default: minor
---

# Update termx from within termx

termx looks for a new release when it starts and every six hours, and
**Check for Updates…** (in the termx menu on macOS, at the bottom of the
sidebar everywhere) looks now. On macOS, on Windows and with the AppImage,
termx downloads the update, verifies its signature and shows _Update
available — Restart to update_; it never restarts on its own, and with
sessions running it asks first and offers **Update on quit**. Installed
from the `.deb`, termx links to the release to download instead.
`updates.check = false` in `config.toml` turns the automatic checks off.
