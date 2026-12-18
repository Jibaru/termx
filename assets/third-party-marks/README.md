# Third-party marks

This folder is for the marks (logos) of the coding agents termx names in its
sidebar, its toolbar and its activity inbox. **It holds none today**, and
termx shows each agent by its name, as text.

Nothing in this folder is covered by the MIT License of termx. Each mark
belongs to its owner and is used under the terms its owner gave.

## The policy

- **No mark without written permission.** The brand rules of the vendors of
  coding agents ask for written permission before their marks are used in
  another product. A mark is added here only once its owner has given that
  permission, in writing, for this use; the permission is kept with the pull
  request that adds it.
- **One colour, as the owner supplies it.** The official one-colour version
  of the mark, unmodified: not redrawn, recoloured, cropped or combined with
  anything else. termx may only tint it with the colour of the text around
  it, where the owner's rules allow that.
- **Only to identify compatible software.** A mark stands for the agent that
  runs in a session, next to the session, and nowhere else: never in the
  icon of termx, its banner, its promotional pictures or videos, or the
  pictures at the top of the README.
- **No ™ on Anthropic names**, and no endorsement implied anywhere. termx is
  an independent project and is not affiliated with or endorsed by
  Anthropic, OpenAI, Google, GitHub, Microsoft, Anomaly, Charm, Earendil,
  Amp Inc., Anysphere, Block or the Linux Foundation. Product names are used
  only to identify compatible software. All trademarks belong to their
  owners.

## Adding a mark

Once permission is given:

1. Add the file here as `<agent id>.svg` (the ids are those of
   `crates/termx-core/src/agent_identity.rs`: `claude-code`, `codex`,
   `gemini-cli`, ...), with a `<agent id>.md` next to it that names the
   owner, the source of the file, the terms of use, and the permission.
2. Add it to `MARKS` in `apps/desktop/src/agents/identity.ts`, and make
   `AgentId::has_mark` say so on the Rust side.
3. Add it to `MARKS` in `scripts/notices.mjs` and run `pnpm notices`, so
   that `THIRD_PARTY_NOTICES.md`, which ships with every installer, lists it
   with its terms.

The mark is then shown only when `sidebar.agent = "logo"`; the default,
`"name"`, keeps showing the name.
