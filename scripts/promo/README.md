# Promo videos

The promotional videos of termx, made from the real frontend and nothing
else drawn by hand:

- **The loop**: 15.6 s, one locked-off shot of the sidebar on a steep plane
  with a tilt-shift depth of field. A session gets a task, asks for
  permission (the attention island springs in and the focus racks to it),
  is allowed, works and finishes. Its last frame meets its first, so it
  loops. In 16:9 and 16:10, silent and with sound.
- **The 40 s piece** (42 s): eight scenes with big headlines over the picture, then the end
  card. Many sessions, statuses that change by themselves, the island,
  Allow from its popover, the activity inbox, the command palette, the card
  shown on hover, and the window on its Liquid Glass.

Rendered videos are not committed. Make them again whenever the window
changes.

## Making them

On a Mac (the window uses SF Pro and SF Mono), with `ffmpeg` on the `PATH`:

```sh
cd scripts/promo
pnpm install                          # once: this is a project of its own
pnpm exec playwright install chromium # once
pnpm capture                          # the shots, from the real frontend
pnpm audio                            # the sound
pnpm render --out ~/Movies/termx      # the videos (default: ./out)
```

`pnpm capture loop` or `pnpm render loop promo` make only those. `pnpm
render` also takes `--webm` (VP9 copies), `--scale 2` (twice the size, which
the 3x captures only half support), and `--keep-masters` (the ProRes masters,
in `<out>/work`) and `--icon <file>` (another icon on the end card, to preview
one that is not in the app yet). `pnpm studio` opens the compositions in Remotion Studio,
after a capture.

What comes out, for each piece: an H.264 MP4 (CRF 17, `yuv420p`,
`+faststart`), a poster PNG and a contact sheet of 12 frames.

| File                           | What                     |
| ------------------------------ | ------------------------ |
| `termx-loop-16x9.mp4`          | The loop, silent         |
| `termx-loop-16x9-sound.mp4`    | The loop, with its sound |
| `termx-loop-16x10[-sound].mp4` | The same, in 16:10       |
| `termx-promo-40s-16x9.mp4`     | The 40 s piece           |

## How it works

1. **Capture** (`capture/`). The README harness
   (`../readme-assets/`) runs the frontend in headless Chromium on a made-up
   workspace, answering its Tauri commands itself: nothing starts termx, a
   shell or Claude Code, and nothing of yours is read. Here, time does not
   run by itself. Playwright's clock holds the timers, `Date` and
   `requestAnimationFrame`, and every CSS and Web Animation is paused and
   moved on by hand (`capture/lib.mjs`), so each frame is exactly 1/30 s
   after the one before, however long a screenshot takes. No frame is
   dropped, and two captures are the same. `capture/shots.mjs` says what
   happens in each shot, frame by frame. Frames and a `meta.json` go to
   `public/captures/`.
2. **Sound** (`audio/synth.mjs`). Synthesised from nothing in plain Node: no
   samples. A warm pad on an open D major chord, a breath of filtered noise,
   singing-bowl strikes when the island appears (A) and when it is allowed
   (D), and soft chimes when a session is done, through a small reverb. No
   beat, no drums, no voice. The loop's sound is periodic: every frequency
   fits its 15.6 s a whole number of times, and the tails wrap round to its
   start. Both are normalised to -20 LUFS integrated.
3. **Composite** (`src/`, Remotion). Each shot is drawn on a plane in CSS 3D
   (`src/lib/TiltPlane.tsx`): the plane once sharp, then in copies blurred
   more and more, masked to the parts further from the line in focus, so the
   band in focus follows the rows of the plane. A vignette and a fine grain
   finish it. The loop dissolves its last second into frames captured before
   its first. The headlines of the 40 s piece are drawn by the video in the
   manner of Apple's product films: big, centred or on a clear part of the
   picture, revealed word by word (a fade up from a blur, on a spring) and
   gone quickly, with the picture dimmed and softened behind them, and the
   moments between them left clean. Key caps show the shortcuts. The end
   card reads the icon of the app (`apps/desktop/src-tauri/icons/source/icon.svg`)
   when it renders, so a new icon needs only a new render.

`src/timeline.json` holds the times of both pieces, shared by the capture,
the sound and the compositions. The cameras are in CSS pixels of the
captured desktop: when the window changes, `pnpm capture` prints the boxes of
the rows and the island, to adjust them by.

## Licences

This folder is a pnpm project of its own, not a member of the termx
workspace: Remotion and its bundler never enter the lockfile of the app, the
install of CI or the bundle, and nothing here is shipped.

[Remotion](https://www.remotion.dev/license) is not under an open-source
licence. Its free licence covers individuals, companies of up to three
people and non-profits, which is the case of termx; a larger company making
these videos would need a Remotion company licence. That is why it is kept
out of the workspace, and so out of `pnpm licenses:check` and
THIRD_PARTY_NOTICES.md, which cover what termx ships. The rest is MIT or
similar (React, Playwright). The headlines use the system font of macOS
(SF Pro) when rendered on a Mac, as the window of termx itself does, and
Inter (SIL Open Font License, loaded from Google Fonts) elsewhere; no font
file is kept here.

The fixtures are made up; so are the wallpapers (CSS gradients) and the
sound.
