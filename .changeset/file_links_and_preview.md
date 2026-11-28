---
default: minor
---

# Open the files a terminal prints, and see what changed, without leaving termx

File paths printed in a terminal are now links, when the file exists:
`src/app.ts`, `./run.sh`, `~/notes.md`, absolute and Windows paths, with a
line and column (`src/app.ts:12:5`, `app.ts(12,5)`, Python's
`File "x.py", line 3`) and `file://` links.

- Cmd+click (Ctrl+click on Windows and Linux) opens the file in a preview
  pane on the right of the window, at that line; with Shift it opens in
  your editor (VS Code when it is installed), at the line. Hovering a link
  says so.
- The preview shows code with colours and line numbers, Markdown rendered
  (without running anything the file holds, and without loading images
  from the web), images and folders. Cmd+F (Ctrl+F) searches the file
  while the preview has the focus. It follows the file as it changes, and
  goes back and forward through what it showed.
- **Show the diff** in the preview compares the file with Git, and
  **Changes** lists every changed file of the session's repository, to
  see what Claude changed: from the header of a pane, the menu of a
  session, or Shift+Cmd+G (Ctrl+Shift+G).
- Shift+Cmd+P (Ctrl+Shift+P) shows or hides the preview, and Shift+Cmd+O
  (Ctrl+Shift+O) previews the last file path the session printed.
