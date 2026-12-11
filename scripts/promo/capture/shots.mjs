// The shots of the promo videos: what the real frontend does, frame by
// frame. Each cue runs before the frame it is keyed on; motion (the pointer,
// the glyphs, the island) then takes the frames after it. The workspace is
// the made-up one of the README harness (../../readme-assets/demo/fixture.ts).

import { readFileSync } from "node:fs";

/** The times of the videos, shared with the compositions and the sound. */
const timeline = JSON.parse(readFileSync(new URL("../src/timeline.json", import.meta.url), "utf8"));
const FPS = timeline.fps;
const s = (seconds) => Math.round(seconds * FPS);
const L = timeline.loop;
const P = timeline.promo;

/** How long the scene `id` of the 40 s piece is on screen, overlaps included. */
function sceneSeconds(id) {
  const at = P.scenes.findIndex((scene) => scene.id === id);
  const next = P.scenes[at + 1];
  return (next ? next.start + P.overlap : P.seconds) - P.scenes[at].start;
}

/** The window of the 40 s piece (the README one is 1360 × 830). */
const PROMO_WINDOW = { width: 1280, height: 800 };

/** The sidebar rows, the island and the bars, recorded for the camera of the videos. */
const MARKS = {
  sidebar: ".sidebar",
  toolbar: ".toolbar",
  island: "[data-testid='attention-island']",
  rowPty: "#session-row-pty",
  rowAuth: "#session-row-auth",
  rowPg: "#session-row-pg",
  rowNotes: "#session-row-notes",
};

// The loop lasts 13 turns of the working glyph (1.2 s each), so that every
// spinner ends where it started; its capture starts `preroll` seconds early,
// and those frames are blended into its last second, so that it loops.

/**
 * The quiet workspace of the loop: everything works, the session of
 * acme-api has just finished, and the window shows the release notes (a
 * calm terminal, behind the focus).
 */
async function loopWorkspace(ctx) {
  await ctx.demo((demo) => {
    demo.setAgent("pg", "working");
    demo.setAgent("ipc", "working");
    demo.setAgent("auth", "done");
  });
  await ctx.click(await ctx.point("#session-row-notes"));
  await ctx.pointer({ x: 2, y: 2 });
}

export const SHOTS = {
  /**
   * The 15.6 s loop: a session of acme-api gets a new task, asks for
   * permission (the island springs in), is allowed, works and finishes.
   * Times are of the loop; the capture starts `preroll` seconds earlier.
   */
  loop: {
    window: { width: 1180, height: 740 },
    scale: 3,
    wallpaper: "graphite",
    frames: s(L.preroll + L.seconds),
    setup: loopWorkspace,
    cues: {
      [s(L.preroll + L.works)]: (ctx) => ctx.demo((demo) => demo.setAgent("auth", "working")),
      [s(L.preroll + L.asks)]: (ctx) => ctx.demo((demo) => demo.askPermission()),
      [s(L.preroll + L.allowed)]: (ctx) => ctx.demo((demo) => demo.approveAuth()),
      [s(L.preroll + L.done)]: (ctx) => ctx.demo((demo) => demo.setAgent("auth", "done")),
    },
    marks: MARKS,
    markAt: [0, s(L.preroll + 5)],
  },

  // --- The 40 s piece ------------------------------------------------------------

  /**
   * Scenes 1 to 3: three sessions work, others change state on their own,
   * then the one of acme-api asks for permission and the island springs in.
   * The window shows a finished session (a calm terminal).
   */
  overview: {
    window: PROMO_WINDOW,
    scale: 3,
    wallpaper: "graphite",
    frames: s(sceneSeconds("overview")),
    async setup(ctx) {
      await ctx.demo((demo) => {
        demo.setAgent("pg", "working");
      });
      await ctx.click(await ctx.point("#session-row-conpty"));
      await ctx.pointer({ x: 2, y: 2 });
    },
    cues: {
      [s(P.overview.notesDone)]: (ctx) => ctx.demo((demo) => demo.setAgent("notes", "done")),
      [s(P.overview.progress1)]: (ctx) => ctx.demo((demo) => demo.setProgress("pty", 72)),
      [s(P.overview.pgDone)]: (ctx) => ctx.demo((demo) => demo.setAgent("pg", "done")),
      [s(P.overview.ipcRetry)]: (ctx) => ctx.demo((demo) => demo.setAgent("ipc", "working")),
      [s(P.overview.progress2)]: (ctx) => ctx.demo((demo) => demo.setProgress("pty", 81)),
      [s(P.overview.asks)]: (ctx) => ctx.demo((demo) => demo.askPermission()),
    },
    marks: MARKS,
    markAt: [0, s(P.overview.asks + 1)],
  },

  /**
   * Scene 4: the pointer opens the island, waits for Allow to arm (a second
   * after the popover opens) and clicks it; the session carries on in the
   * pane below.
   */
  allow: {
    window: PROMO_WINDOW,
    scale: 2,
    wallpaper: "graphite",
    layout: "split",
    frames: s(sceneSeconds("allow")),
    async setup(ctx) {
      await ctx.demo((demo) => {
        demo.setAgent("pg", "done");
        demo.setAgent("notes", "done");
        demo.setAgent("ipc", "working");
        demo.setProgress("pty", 81);
        demo.askPermission();
      });
      await ctx.cursorTo({ x: 1020, y: 640 }, 0);
    },
    cues: {
      [s(P.allow.toIsland)]: async (ctx) => {
        ctx.target = await ctx.point("[data-testid='attention-island-button']", { maxX: 140 });
        await ctx.cursorTo(ctx.target, 700);
      },
      [s(P.allow.openIsland) - 3]: (ctx) => ctx.pressCursor(true),
      [s(P.allow.openIsland)]: async (ctx) => {
        await ctx.click(ctx.target);
        await ctx.pressCursor(false);
      },
      [s(P.allow.toAllow)]: async (ctx) => {
        ctx.target = await ctx.point("[data-testid='waiting-allow']");
        await ctx.cursorTo(ctx.target, 650);
      },
      [s(P.allow.toAllow) + 20]: (ctx) => ctx.pointer(ctx.target),
      [s(P.allow.allow) - 3]: (ctx) => ctx.pressCursor(true),
      [s(P.allow.allow)]: async (ctx) => {
        await ctx.click(ctx.target);
        await ctx.pressCursor(false);
      },
      [s(P.allow.away)]: async (ctx) => {
        await ctx.cursorTo({ x: 1060, y: 700 }, 900);
        await ctx.pointer({ x: 1060, y: 700 });
      },
    },
    marks: { ...MARKS, popover: "[data-testid='waiting-allow']" },
    markAt: [0, s(P.allow.toAllow)],
  },

  /** Scene 5: ⇧⌘I opens the activity inbox (the key caps are drawn by the video). */
  inbox: {
    window: PROMO_WINDOW,
    scale: 2,
    frames: s(sceneSeconds("inbox")),
    cues: {
      [s(P.inbox.open)]: (ctx) => ctx.key("Shift+Meta+KeyI"),
      [s(P.inbox.down1)]: (ctx) => ctx.key("ArrowDown"),
      [s(P.inbox.down2)]: (ctx) => ctx.key("ArrowDown"),
    },
    marks: { inbox: "[data-testid='activity-inbox']" },
    markAt: [s(P.inbox.down2)],
  },

  /** Scene 6: ⇧⌘P opens the command palette, and a few letters find a command. */
  palette: {
    window: PROMO_WINDOW,
    scale: 2,
    frames: s(sceneSeconds("palette")),
    cues: {
      [s(P.palette.open)]: (ctx) => ctx.key("Shift+Meta+KeyP"),
      ...Object.fromEntries(
        [..."split"].map((letter, i) => [s(P.palette.type) + i * 4, (ctx) => ctx.type(letter)]),
      ),
      [s(P.palette.down)]: (ctx) => ctx.key("ArrowDown"),
    },
    marks: { palette: "[role='dialog']" },
    markAt: [s(P.palette.down)],
  },

  /** Scene 7: the pointer rests on the path of a PDF, and the card shows its first page. */
  hover: {
    window: PROMO_WINDOW,
    scale: 3,
    frames: s(sceneSeconds("hover")),
    async setup(ctx) {
      await ctx.demo((demo) => demo.hoverScene());
      await ctx.page.waitForTimeout(600);
      await ctx.cursorTo({ x: 1000, y: 700 }, 0);
    },
    cues: {
      [s(P.hover.move)]: async (ctx) => {
        const link = ctx.app
          .locator(".xterm-rows span")
          .filter({ hasText: /^docs\/pty-batching\.pdf$/ })
          .first();
        const box = await link.boundingBox();
        ctx.target = { x: box.x + box.width * 0.55, y: box.y + box.height / 2 };
        await ctx.cursorTo(ctx.target, 750);
      },
      [s(P.hover.arrive)]: (ctx) => ctx.pointer(ctx.target),
    },
    marks: { card: "[data-testid='hover-card']" },
    markAt: [s(sceneSeconds("hover")) - 2],
  },

  /** Scene 8: the whole window on the wallpaper, its sidebar on the glass. */
  hero: {
    window: PROMO_WINDOW,
    scale: 2,
    frames: s(sceneSeconds("hero")),
    async setup(ctx) {
      await ctx.demo((demo) => demo.setProgress("pty", 81));
    },
    marks: { ...MARKS },
    markAt: [0],
  },
};
