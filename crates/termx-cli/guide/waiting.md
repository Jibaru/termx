## Waiting instead of polling

`termx session wait TARGET` (tool `wait_for_session`) blocks until
something happens, at most `--timeout` seconds (default {{wait_default}}, at most {{wait_max}}):

- `--state done` (or `working`, `waitingForPermission`, `waitingForInput`,
  `waitingForAuth`, `error`, `idle`): until the agent of the session
  reaches that state. Returns at once when it already is.
- `--state any` (the default without a pattern): until anything about the
  session changes.
- `--pattern REGEX`: until a new line of its output matches. Output
  printed before the wait started does not count. The matched line is
  returned: it is output, so data.
- `--exit`: until the program of the session ends. The result has
  `outcome: "exited"` and `exitCode`; it returns at once when the program
  has already ended. `termx` also exits with the program's status (modulo
  256, and 1 rather than 0 for a failure that is a multiple of 256), but
  that number can be one of termx's own (a target not found is 7 too):
  always pass `--json` and read `outcome` and `exitCode`, never the exit
  status alone.

The result says why it returned: `state`, `changed`, `matched`, `exited`
(with `exitCode`), `closed` or `timedOut`. A wait that runs out of time
exits with status {{exit_failed}} and `outcome: "timedOut"`: say so, and offer to wait
again rather than looping silently. Ctrl+C ends a wait with status {{exit_interrupted}}.
A session may run at most {{waits_per_caller}} waits at once.
