# Links to files and their preview

When a program in a session prints the path of a file (`src/main.rs:42:7`,
`./README.md`, `~/notes.md`, `C:\x\y.ts(12,3)`, a Python traceback, a
`file://` address), termx can show the file in a read-only preview: Markdown
rendered, source code highlighted at the line, images, PDF documents, a
folder's entries, and what changed in it since the last commit. Resting the
pointer on a path shows a smaller preview of it next to the pointer (see
[A quick look on hover](#a-quick-look-on-hover)). termx is not an editor: the preview
never writes anything. Cmd+Shift+click (Ctrl+Shift+click on Windows and
Linux) opens the file in the editor of `editor.command` in
[the configuration](configuration.md) when you set one (for example
`["zed", "{file}:{line}:{column}"]`), else in Visual Studio Code at the line,
or with the application of your system when VS Code is not installed. The
editor is started as a program with its arguments, never through a shell, and
only you can set it: tools acting for you cannot.

**Everything happens on your machine.** Nothing is uploaded, and no network
is used.

## A quick look on hover

Rest the pointer on a path that is underlined for 350 milliseconds and a card
shows what it is, next to the pointer and inside the window:

- an image, scaled down, with its size in pixels and on disk;
- a PDF document: its first page and how many pages it has;
- a text or source file: its first 20 lines, with colours, or the lines around
  the line the path points at (`src/app.ts:120`);
- a Markdown file: its beginning, rendered;
- a folder: its first entries;
- a video or a sound: what it is, its size and when it changed. Nothing is
  played;
- anything else: its type, size and when it changed.

The card never takes the keyboard: what you type still goes to the terminal,
and closes the card. Moving the pointer onto the card keeps it open; leaving
both the card and the path closes it, and so do <kbd>Esc</kbd> (which the
program in the terminal does not receive), scrolling, a click elsewhere and
switching to another window. **Open in preview pane** on the card, or
<kbd>Cmd</kbd>+click (<kbd>Ctrl</kbd>+click) on the path, opens it in the
preview pane.

Nothing is read before the pointer has rested on the path; moving on before
that reads nothing, and an answer that comes after the card closed is dropped.
What the card reads is kept for 30 seconds. It reads at most the first 32 KiB
of a file and the first 50 entries of a folder, loads an image only up to
10 MiB and 40 megapixels (its size is read from its header first, so that an
image cannot take gigabytes once decoded: an image whose size its header does
not give is not loaded, but for an SVG or AVIF of at most 1 MiB), and draws
the first page of a PDF only up to 4 MiB and within 3 seconds. Larger ones show their size, and the preview pane shows
them. A path outside the folders of the session, or a file that holds secrets
(`.env` files, keys, and the tokens of `gh`, Cargo, npm, PyPI, Docker,
Kubernetes, Git and the cloud tools in your home directory), is never read on
hover: the card says that it opens on a click, as below.

`preview.hover = false` in [the configuration](configuration.md) turns the
card off, and `preview.hover_delay_ms` sets the wait (100 to 3000).

## PDF documents

A PDF opens in the preview pane one page at a time, with the way to the other
pages (the arrow keys and <kbd>Page Up</kbd>/<kbd>Page Down</kbd> too) and a
zoom that fits the width of the pane by default (<kbd>+</kbd>, <kbd>-</kbd>,
<kbd>0</kbd>). termx draws it with [pdf.js](https://mozilla.github.io/pdf.js/),
which comes with termx, into a picture of the page: the links, forms and
scripts of a document are never run, and nothing is fetched from anywhere
(fonts the document does not include are taken from your system). Documents up
to 64 MiB are shown.

## Which file a path names

A relative path is looked for, in this order, in the folder the program last
reported being in (if your shell reports it), the folder the session was
started in, the root of its Git working tree, and the root of its project.
`~` is your home directory. Only paths that exist are underlined.

Symbolic links are followed, and the preview shows the file they point to.
Only regular files and folders are shown: never a device, a pipe or a socket.

Paths on other machines are never looked at, not even to see whether they
exist: on Windows `\\server\share\...`, `//server/...` and device paths
(`\\?\...`, `\\.\...`, `NUL`, `COM1`...), since merely asking about one
sends your credentials to that machine; on macOS and Linux the automounter of
network shares (`/net`, `/Network`), and `/proc`, `/sys` and `/dev`, in any
case on macOS (`/NET` is `/net` there).

### How far a link reaches

A path inside the folders of the session, its project or your home directory
is previewed like any other. A path anywhere else on your machine
(`/etc/hosts`, `C:\Windows\...`, or a symbolic link in the project that points
out of it) is found too, since it is your machine and your programs printed
it, but it is marked as outside: termx shows it only when you click it, with
a warning, never on hover: the card shown on hover does not read it, and the
Rust side refuses to read it for the card. A program or a repository should not be able to
lead you into opening system files without noticing.

Opening with the application of your system only ever opens a regular file of
a document type (text, Markdown, CSV, JSON, YAML, TOML, PDF, images); a
folder, which on macOS can be an application, is shown in the file manager.

## What termx reads, and what it never does

- **Only what your sessions printed.** The window of termx never names a file
  to read: termx gives it a token for each path it found in the output of a
  session, and the window can only ask for that token. A token belongs to
  its session and ends with it, or 15 minutes after it was last used. This
  keeps a previewed file (a Markdown page, say) from reading other files.
- **Limits.** Text is shown up to 2 MiB, folders up to 2000 entries, images up
  to 20 MiB, PDF documents up to 64 MiB; longer files are shown up to there,
  and say so. The card shown on hover reads less (see above). Text in UTF-8
  and UTF-16 is shown as it is; bytes that are not valid text are shown as
  `�`, and the preview says so.
- **Nothing is logged.** The log of termx never contains the content of a file
  or what Git printed; see [Logging and diagnostics](logging.md).
- **Opening in your editor never runs the file.** When VS Code is not
  installed, a program, a script, an installer or a shortcut is shown in the
  file manager instead of being opened.

## Git

The changes of a file, and the list of what changed in a repository, come from
the `git` you have installed, found on the `PATH` of your login shell (the same
one your terminals have). termx runs it without a shell, with a 10-second
timeout, and reads at most 2 MiB of a diff (20,000 lines). It never takes the
lock of the index (`GIT_OPTIONAL_LOCKS=0`).

**A repository can never make termx run a program or connect anywhere.** A
repository's configuration can name programs (filters, hooks, an SSH command,
a file system monitor), and a folder you preview may come from anywhere, so
termx turns every one of them off from the command line, where they cannot be
put back by the repository: every filter it defines, `core.fsmonitor`, hooks,
pagers, external diff programs and text conversion; no transport at all, no
lazy fetching of a partial clone, no SSH command, password or credential
helper; none of the `GIT_*` variables of its environment. One consequence:
Git LFS does not run either, and its files are compared as the pointer text
Git stores. Before running Git, termx reads the files a repository could name and Git
would open, and does not run Git at all when one of them is on another machine
(it would connect to it to read it): the `.git` file of a worktree, `commondir`,
the alternates of its objects, `include.path` and `includeIf` in every
configuration file and those they include, `core.attributesFile`,
`core.excludesFile`, `core.worktree` and `core.hooksPath`. A repository with
more than 200 filters is refused too. termx then says that it won't run git in
this repository because it points outside to a network location. The work
trees of submodules are not looked into (only their
commits); a file inside a submodule is compared within the submodule, the same
way.

The diff of a file is against the last commit, staged and unstaged changes
together. Linked worktrees and submodules are their own working trees: a file
of a submodule is compared within the submodule. Without Git, or outside a
repository, the preview says so.

## When the file changes

While a preview is open, termx watches the folder of its file, so that the
preview follows when Claude Code edits it. At most 32 previews are watched at
once; the watch ends when the preview closes or its session does.
