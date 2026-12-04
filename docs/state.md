# What termx remembers

termx keeps one small file on your machine, so that it starts the way you
left it: the same sessions, in the same order and layout, with the window
where it was.

**The file never leaves your machine.** termx has no telemetry and no
account. Nothing is synchronised anywhere.

## Where the file is

| Platform | File                                                                     |
| -------- | ------------------------------------------------------------------------ |
| macOS    | `~/Library/Application Support/termx/state.json`                         |
| Linux    | `$XDG_STATE_HOME/termx/state.json`, or `~/.local/state/termx/state.json` |
| Windows  | `%LOCALAPPDATA%\termx\state.json`                                        |

Setting the `TERMX_STATE_DIR` environment variable to a directory makes termx
keep its state there instead. That is how to try termx without touching your
own state, or to run a second, independent termx.

Only your user account can read the file: on macOS and Linux it has mode
`0600`, and on Windows its access list has a single entry, for you, and
inherits nothing from its folder. A file left readable by others by an older
termx, and the copies described [below](#if-the-file-cannot-be-used), are
brought to that when termx starts.

## What is in it

- **Your sessions**: for each one its kind (Claude Code, shell or background
  command), its folder, the name you gave it, the last title its program set,
  its project and Git branch as last seen, when it was created and last
  active and, once known, the identifier of its Claude Code conversation. For
  a background command, also its command line. For Claude Code, the launch
  flags that are replayed (see [below](#launch-flags-of-claude-code)) and the
  names of those that are not, and why the session is not resumed when that
  is something termx cannot see again by looking (a resume that failed, a
  conversation found gone). Whether termx ran as root or as an administrator
  when the session was started.
- **Their order**, and the order of the projects.
- **The layout**: how the main area is split into panes, and which session
  each pane shows.
- **The folders you recently started sessions in**: the 20 most recent.
- **The window**: its size, its position and whether it was maximized.

The command line of a background command is stored exactly as you typed it.
If it contains a secret (a token passed as an argument), that secret is in
the file: prefer an environment variable or a configuration file of the tool
for such values.

## Next to it

- `claude-integration.json`: whether you accepted or declined the termx
  plugin for Claude Code.
- `claude-plugin/`: that plugin, when it is installed, and
  `claude-plugin-install.json`: what your Claude Code settings looked like
  before termx installed it, to give them back exactly (readable by you
  only). See [Claude Code in termx](claude-code.md).

The state of each Claude Code agent (working, waiting...) is never saved.

## What is never in it

- **Nothing that was printed in a terminal.** Scrollback is not stored.
- **Nothing that was typed.**
- **No environment variables.**

## What happens when termx starts again

Programs are not kept running while termx is closed. Each session comes back
_dormant_: it is listed, in its pane, and nothing runs until you start it
(press Enter in its pane). termx never starts a restored session on its own,
so a background command or Claude Code does not run again behind your back.

| Kind               | Resuming it                                                                                                                                                       |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Claude Code        | Runs `claude --resume <conversation>` when termx knows the conversation, otherwise `claude --continue`, which resumes the most recent conversation of the folder. |
| Shell              | Starts a new shell in the same folder.                                                                                                                            |
| Background command | Runs the same command again in the same folder.                                                                                                                   |

### What is never resumed

Some sessions are not resumed, and their pane says why instead of offering
**Resume**:

| Reason                   | What happens                                                                                                                                                                                                                                                                                                                                         | What the pane offers         |
| ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- |
| The folder is gone       | Checked when termx starts and when you resume. The reason goes away once the folder is back.                                                                                                                                                                                                                                                         | Nothing                      |
| The conversation is gone | termx looks for the file of the conversation in the `projects` folder of Claude Code (`$CLAUDE_CONFIG_DIR`, else `~/.claude`), by name only: it never opens it. Only when Claude Code keeps the conversations of the session's folder there and this one is missing, the conversation is not resumed. This is looked at again at every start.        | Start fresh in this folder   |
| The resume failed        | When `claude --resume` (or `--continue`) exits with an error within 30 seconds, before Claude Code reported anything to termx through the hooks of its plugin, the conversation is marked as failed. Without the hooks, termx cannot tell a failed resume from one that worked, and marks nothing. termx never tries it again, even after a restart. | Start fresh in this folder   |
| The command is elevated  | A background command run through `sudo`, `doas`, `su`, `pkexec`, `run0`, `gsudo`, `runas`, PowerShell's `Start-Process -Verb RunAs`, `osascript ... with administrator privileges` and the like, anywhere in the command line, runs once, when you create it, and is never started again by termx.                                                   | Open a shell in this folder  |
| termx runs elevated      | Claude Code and background commands started while termx ran as root (Unix) or as an elevated administrator (Windows), and every one when it runs so now, are not resumed.                                                                                                                                                                            | Start fresh, for Claude Code |

Starting fresh begins a new conversation in the same folder and forgets the
old one, so that the next resume carries on with the new conversation. The
check for elevated commands errs on the side of caution: `echo "sudo is great"` counts
too.

Claude Code keeps which folders you trusted in `~/.claude.json`, together with
your account and possibly secrets (an API key, the environment of MCP
servers). termx does not read that file, so it does not know which folders
are trusted; Claude Code asks again itself when it needs to.

### Launch flags of Claude Code

A Claude Code session can be started with flags, in the **Flags** field of
the new-session dialog. They are split as a shell would, without expanding
anything, and used as typed for the first start only. Every later start,
resuming or not, in the same run or after a restart, uses only these:

| Flag                                      | Replayed                                                                      |
| ----------------------------------------- | ----------------------------------------------------------------------------- |
| `--model`, `--fallback-model`             | With their value                                                              |
| `--permission-mode`                       | Only `default`, `acceptEdits`, `plan` or `dontAsk`: never `bypassPermissions` |
| `--add-dir`                               | With its folders                                                              |
| `--disallowedTools`, `--disallowed-tools` | With their tools                                                              |
| `--verbose`                               | Yes                                                                           |

Everything else is dropped: flags that skip permission prompts
(`--dangerously-skip-permissions`, `--allowedTools`), flags that may carry a
secret (`--mcp-config`, `--settings`), a prompt, and any flag termx does not
know, with the words that follow it. A value with a double quote, `%`, `&`,
`|`, `<`, `>`, `^`, a backquote or a trailing backslash is dropped too: on
Windows it could change the command line Claude Code receives. Only the flags
that are replayed are saved; of the others, only their names, which the pane
lists as "Not replayed". The values of flags that are dropped are never saved.

Claude Code and background commands are started by your shell, the same way
it starts for a terminal, so they find what your shell profile puts on
`PATH`. If the profile keeps the command from running, for instance a
`.zshrc` that starts another shell with `exec`, the session says so instead
of leaving you at a bare prompt. With a shell termx does not know (tcsh,
nushell and others), they are started by `/bin/sh` with the `PATH` of your
shell, so `claude` must be a program on `PATH` rather than an alias.

Closing a session, or quitting termx, ends everything the session started,
including programs that ignore the hang-up signal and programs started in
the background. When a Claude Code session or a background command ends on
its own, what it left running is ended too, since nothing can reach it any
more. When the shell of a shell session exits, the jobs it left keep
running, as in other terminals, until you quit termx. A program that
detaches on purpose, as a daemon does, is left alone.

## When it is saved

What you do on purpose is saved at once: creating, closing, renaming or
reordering a session or a project, and changing the layout. What changes
often (titles set by programs, activity, Git branches, the window, a
divider being dragged, the focus) is saved after a second without changes,
and at most five seconds after the first one. Everything is saved when
termx quits. So if termx crashes, at most the last few seconds of such
changes are lost.

If saving fails, for example because the disk is full, termx keeps trying
every few seconds and tells the interface, which warns you that your changes
are not being saved. Saving resumes on its own once it works again.

## Two termx running at once

The first termx to start owns the state: it restores it and saves it. A
second one started while the first is running starts empty, offers the same
recent folders, and **does not save anything**: what you open in it is not
there after a restart. This keeps two instances from resuming the same
Claude Code conversation twice, and from overwriting each other's sessions.

To run two independent instances, give the second one its own
`TERMX_STATE_DIR`.

## If the file cannot be used

termx always starts, and never throws your state away without keeping a
copy next to it:

| The file                            | What termx does                                                          |
| ----------------------------------- | ------------------------------------------------------------------------ |
| Is damaged                          | Moves it to `state.corrupt-<time>-<n>.json` and starts empty.            |
| Was written by a newer termx        | Copies it to `state.future-v<version>-<time>-<n>.json` and starts empty. |
| Was written by an older termx       | Copies it to `state.v<version>-<time>-<n>.json` and converts it.         |
| Has entries termx does not accept   | Copies it to `state.partial-<time>-<n>.json` and drops those entries.    |
| Cannot be read, or cannot be copied | Leaves it alone and saves nothing during this run.                       |

Each of these is recorded as a warning in the [log](logging.md). The five
most recent copies are kept.

To start from scratch, quit termx and delete `state.json`.
