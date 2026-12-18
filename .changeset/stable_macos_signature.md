---
default: patch
---

# Keep macOS permissions across updates

macOS forgot the permissions you gave termx, such as the microphone for the
programs run in it, every time termx updated, and asked again or refused:
each release was signed in a way that made it a new app to macOS. Releases
are now all signed with the same certificate, so macOS recognises every
update as the same termx. You may be asked once more after the first update
signed this way; after that, your permissions stay. macOS still warns the
first time you open a downloaded termx, as before.
