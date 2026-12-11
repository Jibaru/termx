---
default: patch
---

# A change that could not be saved is no longer shown as saved

When saving the workspace failed (a full disk, a folder that cannot be
written), a save that had started just before could finish last and mark the
workspace as saved again, although the latest change was not on disk. Saves
now run one at a time, so the state shown is always that of the latest save.
