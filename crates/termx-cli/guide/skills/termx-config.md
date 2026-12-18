---
name: termx-config
description: Change the settings of termx, the terminal this session runs in - its font and size, theme and colours, key bindings, notifications and other behaviour - safely, through termx's own tools. Use when the user asks to change how termx looks or behaves.
when_to_use: The user says things like "make the font bigger", "use a light theme", "bind Cmd+Shift+X to clear the terminal", "turn off done notifications", "change my termx settings", or asks what termx can be configured to do.
allowed-tools: mcp__plugin_termx_termx__get_config mcp__plugin_termx_termx__get_config_schema mcp__plugin_termx_termx__list_themes mcp__plugin_termx_termx__list_keybindings
---

# Settings of termx

Everything here only works inside termx. Outside it, the tools say so:
tell the user to run Claude Code in a termx terminal.
