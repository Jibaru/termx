// Frame-exact capture of the real termx frontend, for the promo videos.
//
// The page is the README harness (../../readme-assets): the real frontend in
// a macOS window drawn by demo/frame.html, with Tauri's IPC answered by a
// made-up workspace. Here, time does not run by itself: Playwright's clock
// holds every timer, `Date` and `requestAnimationFrame`, and every CSS and
// Web Animation is paused and moved on by hand, so that each frame is
// exactly 1/fps after the one before, however long a screenshot takes. No
// frame is dropped and two captures of a shot are the same.

import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";

/** Where the fake clock starts: a fixed morning, so that "now" and "1m" do not drift. */
const T0 = new Date("2026-03-02T10:00:00Z").getTime();

/**
 * Runs in every document (the desktop and the frame of termx): moves the
 * animations of the document on by `dt` milliseconds and holds them there.
 * An animation met for the first time keeps the time it has (one started
 * before the clock stopped), or at most one step (one started since).
 */
function installAnimationClock() {
  const times = new WeakMap();
  let stepped = false;
  window.__promoStep = (dt) => {
    for (const animation of document.getAnimations()) {
      let t = times.get(animation);
      if (t === undefined) {
        const current = Number(animation.currentTime ?? 0);
        t = stepped ? Math.min(current, dt) : current;
      } else {
        t += dt;
      }
      times.set(animation, t);
      const end = animation.effect?.getComputedTiming().endTime;
      if (typeof end === "number" && Number.isFinite(end) && t >= end) {
        // Finished: let it end as it would, with its events.
        animation.finish();
        continue;
      }
      animation.pause();
      animation.currentTime = t;
    }
    stepped = true;
  };
}

/** The pointer and the key caps drawn over the desktop (headless Chromium draws neither). */
const OVERLAY_CSS = `
  #promo-cursor { position: fixed; left: 0; top: 0; z-index: 99999; pointer-events: none;
    width: 26px; height: 26px; transition: transform var(--move, 600ms) cubic-bezier(.45,0,.2,1), scale 120ms;
    filter: drop-shadow(0 1px 2px rgba(0,0,0,.45)); }
  #promo-cursor.press { scale: .86; }
  #promo-keys { position: fixed; left: 50%; bottom: 64px; translate: -50% 0; z-index: 99999;
    pointer-events: none; display: flex; gap: 8px; align-items: center; padding: 10px 16px;
    border-radius: 16px; background: rgba(28,28,30,.86); backdrop-filter: blur(20px) saturate(180%);
    box-shadow: 0 0 0 0.5px rgba(255,255,255,.2), 0 12px 34px rgba(0,0,0,.45);
    color: #f5f5f7; font: 600 17px/1 -apple-system, sans-serif;
    opacity: 0; transition: opacity 200ms, translate 260ms cubic-bezier(.2,.8,.2,1); }
  #promo-keys.show { opacity: 1; translate: -50% -6px; }
  #promo-keys kbd { font: 500 17px/1 -apple-system, sans-serif; min-width: 30px; text-align: center;
    padding: 7px 8px; border-radius: 8px; background: rgba(255,255,255,.14);
    box-shadow: inset 0 0 0 0.5px rgba(255,255,255,.24), 0 1px 0 rgba(0,0,0,.3); }
  #promo-keys span { color: rgba(245,245,247,.8); font-weight: 500; margin-left: 6px; }`;

/** Waits for the tasks the page queued (React renders on a MessageChannel, which the clock does not hold). */
const settle = (frame) =>
  frame.evaluate(
    () =>
      new Promise((resolve) => {
        let left = 3;
        const channel = new MessageChannel();
        channel.port1.onmessage = () => {
          left -= 1;
          if (left === 0) resolve();
          else channel.port2.postMessage(0);
        };
        channel.port2.postMessage(0);
      }),
  );

/**
 * Opens the desktop with termx in it, its clock stopped. Returns the page
 * (the desktop), `app` (the frame of termx), `origin` (where the window is
 * on the desktop) and `ctx`, what the cues of a shot use.
 */
export async function openDesktop(browser, url, shot) {
  const window = shot.window;
  const margin = shot.margin ?? { x: 40, y: 40 };
  const viewport = { width: window.width + 2 * margin.x, height: window.height + 2 * margin.y };
  const page = await browser.newPage({ viewport, deviceScaleFactor: shot.scale ?? 3 });
  page.on("pageerror", (error) => {
    console.error(`page error: ${error.message}`);
  });
  await page.clock.install({ time: T0 });
  await page.addInitScript(installAnimationClock);
  await page.addInitScript((width) => {
    try {
      localStorage.setItem("termx.previewWidth", JSON.stringify(width));
    } catch {
      // Nothing to remember then.
    }
  }, shot.previewWidth ?? 440);
  const query = new URLSearchParams({
    theme: shot.theme ?? "termx-dark",
    layout: shot.layout ?? "single",
    w: String(window.width),
    h: String(window.height),
    ...(shot.wallpaper ? { wallpaper: shot.wallpaper } : {}),
  });
  await page.goto(`${url}?${query.toString()}`);
  let app;
  for (let i = 0; i < 200 && !app; i++) {
    app = page.frames().find((f) => f.url().includes("/demo.html"));
    if (!app) await page.waitForTimeout(50);
  }
  if (!app) throw new Error("the frame of termx did not load");
  await app.waitForFunction(() => window.demo?.ready);
  await app.locator(".xterm-rows").first().waitFor();
  await page.waitForTimeout(1200);
  await page.addStyleTag({ content: OVERLAY_CSS });
  await page.evaluate(() => {
    const cursor = document.createElement("div");
    cursor.id = "promo-cursor";
    cursor.innerHTML =
      '<svg viewBox="0 0 22 22" width="26" height="26"><path d="M3 2 L3 18 L7.5 14 L10.5 20.5 L13 19.4 L10 13 L16 13 Z" fill="#000" stroke="#fff" stroke-width="1.4" stroke-linejoin="round"/></svg>';
    cursor.style.transform = "translate(-60px, -60px)";
    document.body.append(cursor);
    const keys = document.createElement("div");
    keys.id = "promo-keys";
    document.body.append(keys);
  });
  const origin = { x: margin.x, y: margin.y };
  const ctx = makeContext(page, app, origin, shot.fps ?? 30);
  if (shot.setup) await shot.setup(ctx);
  // Let the setup draw, then stop the clock.
  await page.waitForTimeout(700);
  await page.clock.pauseAt(T0 + 60_000);
  await app.evaluate(() => {
    window.focus();
  });
  return { page, app, origin, viewport, ctx };
}

/** What the cues of a shot can do. Each is instant; motion takes frames of the shot. */
function makeContext(page, app, origin, fps) {
  const ctx = {
    page,
    app,
    origin,
    fps,
    /** Runs `fn(window.demo, arg)` in the frame of termx. */
    demo: (fn, arg) => app.evaluate(`(${fn.toString()})(window.demo, ${JSON.stringify(arg)})`),
    /** The centre of `selector` (or a point at `dx`, `dy` of its box), on the desktop. */
    async point(selector, { dx = 0.5, dy = 0.5, maxX = Infinity } = {}) {
      const box = await app.locator(selector).first().boundingBox();
      if (!box) throw new Error(`nothing at ${selector}`);
      return { x: box.x + Math.min(box.width * dx, maxX), y: box.y + box.height * dy };
    },
    /** Sends the drawn pointer to `x`, `y` over `ms` (it moves while frames are taken). */
    async cursorTo({ x, y }, ms = 650) {
      await page.evaluate(
        ({ x, y, ms }) => {
          const cursor = document.getElementById("promo-cursor");
          cursor.style.setProperty("--move", `${String(ms)}ms`);
          cursor.style.transform = `translate(${String(x - 4)}px, ${String(y - 3)}px)`;
        },
        { x, y, ms },
      );
    },
    /** Puts the real pointer at `x`, `y` (hover effects follow it). */
    async pointer({ x, y }) {
      await page.mouse.move(x, y);
    },
    async pressCursor(down) {
      await page.evaluate((down) => {
        document.getElementById("promo-cursor").classList.toggle("press", down);
      }, down);
    },
    async click({ x, y }) {
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.up();
    },
    /** Shows key caps, with what they do, at the bottom of the desktop. */
    async showKeys(caps, label) {
      await page.evaluate(
        ({ caps, label }) => {
          const keys = document.getElementById("promo-keys");
          keys.innerHTML = `${caps.map((cap) => `<kbd>${cap}</kbd>`).join("")}<span>${label}</span>`;
          keys.classList.add("show");
        },
        { caps, label },
      );
    },
    async hideKeys() {
      await page.evaluate(() => document.getElementById("promo-keys").classList.remove("show"));
    },
    key: (key) => page.keyboard.press(key),
    type: (text) => page.keyboard.type(text),
  };
  return ctx;
}

/** Boxes of `selectors` in the frame of termx, on the desktop; null when not there. */
async function boxes(app, selectors) {
  const found = {};
  for (const [name, selector] of Object.entries(selectors)) {
    const locator = app.locator(selector).first();
    found[name] = (await locator.count()) > 0 ? await locator.boundingBox() : null;
  }
  return found;
}

/**
 * Captures `shot` into `<out>/<shot.name>/`: frames 00000.jpg… and
 * meta.json (the frame rate, the scale, the window and the boxes of the
 * `marks` at the frames of `markAt`, all in CSS pixels of the desktop).
 */
export async function captureShot(browser, url, shot, out) {
  const dir = join(out, shot.name);
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const fps = shot.fps ?? 30;
  const dt = 1000 / fps;
  const { page, app, origin, viewport, ctx } = await openDesktop(browser, url, shot);
  const marks = {};
  const started = Date.now();
  for (let frame = 0; frame < shot.frames; frame++) {
    const cue = shot.cues?.[frame];
    if (cue) await cue(ctx);
    await page.clock.runFor(dt);
    for (const f of page.frames()) await settle(f);
    for (const f of page.frames()) await f.evaluate((dt) => window.__promoStep(dt), dt);
    if (shot.markAt?.includes(frame)) marks[frame] = await boxes(app, shot.marks ?? {});
    await page.screenshot({
      path: join(dir, `${String(frame).padStart(5, "0")}.jpg`),
      type: "jpeg",
      quality: 93,
    });
    if (frame % 60 === 0) {
      const each = (Date.now() - started) / (frame + 1);
      process.stdout.write(
        `\r${shot.name}: ${String(frame)}/${String(shot.frames)}  ${each.toFixed(0)} ms/frame `,
      );
    }
  }
  process.stdout.write("\n");
  const meta = {
    name: shot.name,
    fps,
    frames: shot.frames,
    scale: shot.scale ?? 3,
    viewport,
    window: { ...origin, ...shot.window },
    marks,
  };
  writeFileSync(join(dir, "meta.json"), `${JSON.stringify(meta, null, 2)}\n`);
  await page.close();
  return meta;
}
