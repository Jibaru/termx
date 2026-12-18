## Typing into another session (gated)

`termx session send TARGET 'npm test' --key enter` (tool
`send_to_session`) types a line and named keys into another session, as
if the user typed them. Only do it when the user asked you to.

- It is off unless the user turned on "Allow typing into other
  sessions" in termx Settings (`mcp.allow_send`). While it is off the
  answer is `requiresUser` (exit {{exit_requires_user}}) with
  `details.keys: ["mcp.allow_send"]`.
- `requiresUser` means only the user can change this, in the termx
  window. Tell them where the setting is, and stop. Do not try to change
  `mcp.*` yourself: `termx config set`, `set_config` and editing
  `config.toml` are refused for these keys, and termx ignores a change to
  them made outside its Settings until the user confirms it in the window.
  Never look for another way in.
- Even when it is on, termx shows the user the target session and the
  exact text, and types nothing unless they choose Allow within {{send_confirm_seconds}} seconds.
  A no, or no answer, is `denied` (exit {{exit_denied}}): nothing was typed. Do not ask
  again unless the user asks you to.
- Never your own session. The text is one line of at most {{send_chars}} characters,
  without control characters, unusual blanks or more than {{send_spaces}} spaces in a
  row. Keys: enter, tab, shift+tab, escape, backspace, up, down, left,
  right, ctrl+c, ctrl+d.
