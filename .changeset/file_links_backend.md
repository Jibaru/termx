---
default: minor
---

# Find the files your sessions print, and read them safely

termx can now tell which of the paths printed in a session (`src/main.rs:42:7`,
`./README.md`, `~/notes.md`, `C:\x\y.ts(12,3)`, Python tracebacks, `file://`
addresses) name a file or folder that exists, looking in the folder of the
session, its Git working tree and its project. It reads them for a read-only
preview (Markdown, code with its language, images, folders), shows what changed
in a file or a repository since the last commit with the `git` you have
installed, opens a file in Visual Studio Code at the line (or with the
application of your system), and follows a previewed file as it changes. The
window can only read the paths your sessions printed, through short-lived
tokens; see [Links to files and their preview](docs/links-and-preview.md).
