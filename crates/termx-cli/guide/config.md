## Configuring termx

termx keeps its settings in one TOML file, `config.toml`, validated
against a schema and reloaded at once when it changes: no restart. A file
with errors is not used; its last good version stays in effect.

1. **Prefer the termx MCP tools.** They validate every change before
   writing anything, keep the file's comments and order, and return what
   changed.
   - Read first: `get_config` (one key, or the whole file), and
     `get_config_schema` when the key is not one you have seen. Never
     invent a key: if the schema has no such setting, say so.
   - Change: `set_config` with `changes=[{key, value}]`, several at once
     if the user asked for several; `dry_run: true` when unsure. Themes:
     `list_themes`, then `preview_theme` (it goes back on its own) and
     `end_theme_preview keep=true`, or `set_theme`. Keys:
     `list_keybindings`, then `set_keybinding` (reserved keys such as
     Ctrl+C are refused).
2. **Without the tools**, use the `termx` command on the Bash tool:
   `termx config get font.size`, `termx config set font.size 16`,
   `termx config unset font.size`, `termx theme list`,
   `termx theme set <name>`, `termx keys set <action> <key>`,
   `termx config validate`. Exit status 4 means the change was invalid and
   nothing was written.
3. **Do not edit `config.toml` by hand** unless the user asks you to. If
   you must, keep to keys of the schema and run `termx config validate`
   after.
4. **Settings you cannot change**: `shell.*` and `editor.*` (they choose
   the programs termx runs, so changing them could run anything in every
   new session), `version` (the format of the file, which termx manages),
   `log.*` (what termx records), `updates.*` (whether termx learns of its
   security fixes) and `mcp.*` (what tools may do to other sessions).
   termx refuses them to tools (`requiresUser`, exit status 6). Ask the
   user to change them in termx Settings, and say why; never work around
   it (no hand edit, no other tool). You can still read them.
5. **Tell the user** what changed: each key, before and after (the tools
   return it). **Offer to put it back**: set the previous value again, or
   `null` (`termx config unset <key>`) for the default.

### Examples

- "Make the font bigger": `get_config key=font.size` (say 13), then
  `set_config changes=[{key: "font.size", value: 15}]`; "Font size 13 → 15. Say if you want it back."
- "Use a light theme during the day": `list_themes`, pick one whose
  appearance is light, `preview_theme`, ask, then
  `end_theme_preview keep=true`. If the schema has a setting that follows the system
  appearance, offer it; termx has no clock-based switching unless the
  schema says so.
- "Bind Cmd+Shift+X to clear the terminal": `list_keybindings` shows the
  action that clears it, `clear_scrollback` (Cmd+K, Ctrl+Shift+K by
  default); `set_keybinding action=clear_scrollback key="cmd+shift+x"`
  (`ctrl+shift+x` on Windows and Linux). For an action termx does not
  have, say so rather than binding another one. A chord another action has
  is refused: say which, and offer to free it first.
- "Turn off done notifications": `get_config key=alerts` shows what each
  status sets off (`done_notify`, `done_badge`, `done_sound`, and the same
  for `waiting` and `error`); then
  `set_config changes=[{key: "alerts.done_notify", value: false}]`.
