## Following events

`termx events --json` prints one JSON object per line as things happen to
the sessions of your project, until you stop it (Ctrl+C, status {{exit_interrupted}}) or
termx ends the stream. `--session TARGET` follows one session, and ends
when that session closes.

Each line is `{"type", "at", "session", "payload"}`, `at` in milliseconds
since 1970:

| type                     | payload                                                 |
| ------------------------ | ------------------------------------------------------- |
| `session_created`        | `{"kind", "agentId"}`                                   |
| `session_closed`         | `{}`                                                    |
| `session_exited`         | `{"exitCode"}`, `null` when a signal ended it           |
| `agent_state_changed`    | `{"state", "agentId"}`                                  |
| `program_status_changed` | `{"state", "kind", "progress"}`                         |
| `title_changed`          | `{"source"}`: `user` or `task`, never the title         |
| `focus_changed`          | `{}`; `session` is the newly focused session, or `null` |

`agentId` is the coding agent termx found running in the session
(`claude-code`, `codex`...), as `session list` says it, or `null`.

Events are metadata only: never output, never a title or message a
program chose, never the clipboard or a link. Only a verified program
(see `whoami`) may follow events, and only for its project unless the user
allows every session. A session may run {{streams_per_caller}} streams at once, and termx
{{streams}} in all, for every session and project together; a client that does not read its lines is dropped. Use events to
react to changes across several sessions; for one condition on one
session, a wait is simpler.
