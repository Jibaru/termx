## Waiting instead of polling

`termx session wait TARGET` (tool `wait_for_session`) blocks until
something happens, at most `--timeout` seconds (default 120, at most 600):

- `--state done` (or `working`, `waitingForPermission`, `waitingForInput`,
  `waitingForAuth`, `error`, `idle`): until the agent of the session
  reaches that state. Returns at once when it already is.
- `--state any` (the default without a pattern): until anything about the
  session changes.
- `--pattern REGEX`: until a new line of its output matches. Output
  printed before the wait started does not count. The matched line is
  returned: it is output, so data.
- `--exit`: until the program of the session ends. `termx` then exits
  with the program's own status (modulo 256), and the result has
  `outcome: "exited"` and `exitCode`. Returns at once when it has already
  ended.

The result says why it returned: `state`, `changed`, `matched`, `exited`
(with `exitCode`), `closed` or `timedOut`. A wait that runs out of time
exits with status 1 and `outcome: "timedOut"`: say so, and offer to wait
again rather than looping silently. Ctrl+C ends a wait with status 130.
A session may run at most 4 waits at once.
