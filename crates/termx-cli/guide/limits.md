## What is not possible, and why

- **Starting a program or running a command** (`termx run`, a
  background session with your command): termx would run it outside your
  sandbox and your permission prompts. Opening a shell or Claude Code
  session in a folder is allowed (`termx session new`); anything that
  runs a command is refused with `requiresUser`: ask the user to start it
  from termx.
- **Typing without the user's approval**: there is no raw key path; every
  send is shown to the user and needs Allow, and is off unless the user
  turned it on.
- **Changing what tools may do**: `mcp.*`, `shell.*`, `editor.*`,
  `log.*`, `updates.*` and `version` are the user's. Ask them.
- **Being someone else**: `self` and every check of who you are come from
  your processes; setting `TERMX_SESSION_ID` gets you nothing more.
- **Reading other projects**: only with the user's `readScope: "all"`.
- **Retitling a session the user named**: their name always wins; your
  title goes to your own session only.
- **Controlling termx from another machine, or scripting it** with a
  generic remote procedure call or an embedded language: termx only
  listens on a local socket of this user, with a secret it gives to the
  programs of its terminals.
- **Installing the plugin without the user**: `termx skill setup` and
  `remove` always ask the user, in the termx window or, outside termx, on
  the terminal (the whole word `yes`), and have no option to skip that. Do
  not run them unless the user asked. The terminal question guards against
  an install nobody meant (a script, a pipe, a slip); it is not a defence
  against a hostile program of this user, which could edit Claude Code's
  settings itself anyway.
