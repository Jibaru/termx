## Naming a session: targets

Every command and tool that acts on another session takes a target. termx
resolves it to exactly one session before doing anything:

<!-- generated:targets -->

- A title is compared exactly, ignoring case and surrounding blanks; it
  is not a search. A name the user typed in the window counts, and so does
  a task title (what `termx session rename`, or `--name` of
  `termx session new`, gives). Either counts only when no other session,
  in any project, shows the same text: a copy makes the target ambiguous,
  never the copy. The title a program sets for its terminal never counts.
  `self` and `focused` are keywords, never titles.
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
