// Captures the shots of the promo videos from the real termx frontend into
// public/captures/<shot>/ (frames and meta.json), where the Remotion
// compositions read them. See ../README.md.
//
//   pnpm capture             every shot
//   pnpm capture loop        only those named (see shots.mjs)

import { fileURLToPath } from "node:url";

import { chromium } from "playwright";

import { startDemoServer } from "../../readme-assets/server.mjs";
import { captureShot } from "./lib.mjs";
import { SHOTS } from "./shots.mjs";

const OUT =
  process.env.PROMO_CAPTURES ?? fileURLToPath(new URL("../public/captures/", import.meta.url));

const wanted = process.argv.slice(2);
for (const name of wanted) {
  if (!(name in SHOTS)) throw new Error(`unknown shot ${name}: ${Object.keys(SHOTS).join(", ")}`);
}
const server = await startDemoServer();
const browser = await chromium.launch();
try {
  for (const [name, shot] of Object.entries(SHOTS)) {
    if (wanted.length > 0 && !wanted.includes(name)) continue;
    const meta = await captureShot(browser, server.url, { name, ...shot }, OUT);
    console.log(`${name}: ${String(meta.frames)} frames`);
    for (const [frame, boxes] of Object.entries(meta.marks)) {
      const line = Object.entries(boxes)
        .filter(([, box]) => box)
        .map(([k, b]) => `${k}=${[b.x, b.y, b.width, b.height].map((v) => v.toFixed(0)).join(",")}`)
        .join(" ");
      console.log(`  @${frame} ${line}`);
    }
  }
} finally {
  await browser.close();
  await server.close();
}
