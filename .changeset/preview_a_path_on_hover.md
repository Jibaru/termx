---
default: minor
---

# Preview a path on hover, and PDF documents in the preview pane

Resting the pointer on a file path in a terminal for a moment shows a card
next to it with a quick look at the file: an image with its size, the first
page of a PDF, the first lines of a file (around the line the path points
at), a short excerpt of Markdown, the first entries of a folder, or the type,
size and date of anything else. The keyboard stays in the terminal; moving
away, scrolling, typing or Escape closes the card, and **Open in preview
pane** opens the file in the pane. A path outside the folders of the session
is never read on hover. `preview.hover` turns the card off, and
`preview.hover_delay_ms` sets how long to wait (350 ms by default), in
`config.toml` and in the settings.

The preview pane now shows PDF documents, a page at a time, with the way to
the other pages and a zoom. They are drawn with pdf.js, which comes with
termx: nothing in a document is run, and nothing is fetched.
