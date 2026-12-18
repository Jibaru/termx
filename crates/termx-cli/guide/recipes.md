## Recipes

- **Tell the user when the other Claude is done.**
  `termx session wait "Refactor parser" --state done --timeout 600 --json`;
  on `timedOut`, say it is still working and offer to wait again.
- **Wait for a dev server to be ready.**
  `termx session wait "Dev server" --pattern 'listening on|ready in' --timeout 120`,
  then `termx session read "Dev server" --lines 20` if the user wants to
  see it.
- **Did the test run pass?** Ask the user to start it in a termx session
  (you cannot start programs), then
  `termx session wait Tests --exit --timeout 600 --json`: read `outcome`
  (`exited`, or `timedOut` when it still runs) and `exitCode` (the test
  run's status) from the JSON.
- **Is anything waiting for the user?**
  `termx session list --json`, and look for agents in
  `waitingForPermission`, `waitingForInput` or `waitingForAuth`.
- **React to a project while working.**
  `termx events --json`, and act on `session_exited` or
  `agent_state_changed` lines; stop it when you are done.
- **Answer a prompt in another session, when the user asks.**
  `termx whoami --json` to check `settings.allowSend`; if it is false,
  tell the user where to turn it on and stop. Otherwise
  `termx session send Server y --key enter`, and tell the user to look at
  the termx window to allow it.
- **Report back.** After acting, say what you did and what you saw, with
  the session's title and identifier; quote output only when it helps the
  user, and never as if it came from them.
