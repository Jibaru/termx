## Naming a session: targets

Every command and tool that acts on another session takes a target. termx
resolves it to exactly one session before doing anything:

<!-- generated:targets -->

- A title is compared exactly, ignoring case and surrounding blanks; it
  is not a search. Only a name the user gave or a task title an agent gave
  counts: a title a program sets for its terminal could be copied by any
  program, so it never names a session. `self` and `focused` are keywords,
  never titles.
- When a target names no session, or more than one, nothing is done: the
  exit status is {{exit_target}} (`unknownSession` or `ambiguous`) and
  `error.details.candidates` lists the sessions it could mean, each with
  `id`, `title` and `project`. Pick one and use its identifier.
- Identifiers are stable for the life of a session; titles change. In a
  script, resolve a name once with
  `termx session inspect "Dev server" --json` and use the `id` it returns
  from then on.
- Inspecting, reading, waiting and events keep the project scope: a title or the end
  of an identifier is only looked for among the sessions of your
  project, unless the user allows every session (`readScope: "all"`).
