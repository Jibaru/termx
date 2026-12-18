## Who you are: `whoami` and `self`

Start with `termx whoami --json` (tool `whoami`). termx answers from the
processes it started, not from what a program says about itself:

- `verified: true` and `session`: termx found the session you run in.
  `project` and `folder` are those of that session.
- `verified: false`: termx cannot tell which session runs you (you were
  not started by termx, or through something that hides your parent
  processes). You then have no `self`, and you may not read, wait on or
  follow sessions. `TERMX_SESSION_ID` in your environment does not change
  this: termx never takes a program's word for who it is.
- `settings` says what the user allows tools to do: `allowSend` (typing
  into other sessions, still asked one send at a time), `readScope`
  (`project` or `all`) and `autoTitle` (whether you may title your own
  session).
- `socketReachable: false` (exit status 3) means termx is not there: you
  are outside termx, or it quit.

`self` is a target (see below) meaning the session `whoami` found. Use it
to inspect your own session or to give it a title; never to type into it.
