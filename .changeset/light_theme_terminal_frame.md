---
default: patch
---

# Remove the dark frame around the terminal in light themes

In a light theme, a dark band showed around the terminal: the margin between
the terminal and the edges of its pane kept the background of the default dark
theme. The pane now takes the background of the active theme, and follows it
when the theme changes or `config.toml` is edited, without a restart.
