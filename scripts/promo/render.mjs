// Renders the promo videos from the captures (pnpm capture) and the sound
// (pnpm audio): each composition to a ProRes master, then H.264 (and VP9)
// for sharing, a poster and a contact sheet. See README.md.
//
//   pnpm render                         everything, into out/
//   pnpm render loop promo              only those (see TARGETS)
//   pnpm render --out /some/dir --webm  elsewhere, with VP9 copies too
//   pnpm render --scale 2               at 2x (3840×2160 for 16:9)
//   pnpm render --keep-masters          keeps the ProRes masters in <out>/work
//   pnpm render --icon new.svg          another icon on the end card, to preview it

import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, rmSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const ICON = fileURLToPath(
  new URL("../../apps/desktop/src-tauri/icons/source/icon.svg", import.meta.url),
);
const REMOTION = join(here, "node_modules", ".bin", "remotion");

const args = process.argv.slice(2);
const option = (name, fallback) => {
  const at = args.indexOf(`--${name}`);
  if (at < 0) return fallback;
  const [, value] = args.splice(at, 2);
  return value;
};
const flag = (name) => {
  const at = args.indexOf(`--${name}`);
  if (at >= 0) args.splice(at, 1);
  return at >= 0;
};
const OUT = resolve(option("out", join(here, "out")));
const SCALE = Number(option("scale", "1"));
const WEBM = flag("webm");
const KEEP = flag("keep-masters") || Boolean(process.env.KEEP_MASTERS);
// Another icon for the end card, to preview one that is not in the app yet.
const ICON_SOURCE = resolve(option("icon", ICON));
const wanted = args;

/**
 * What is made. Each composition is rendered once, with its sound, and
 * encoded into `outputs`: `sound: false` drops the audio.
 */
const TARGETS = {
  loop: {
    composition: "Loop16x9",
    props: { sound: true },
    outputs: [
      { name: "termx-loop-16x9", sound: false },
      { name: "termx-loop-16x9-sound", sound: true },
    ],
    poster: 5.2,
  },
  "loop-16x10": {
    composition: "Loop16x10",
    props: { sound: true },
    outputs: [
      { name: "termx-loop-16x10", sound: false },
      { name: "termx-loop-16x10-sound", sound: true },
    ],
    poster: 5.2,
  },
  promo: {
    composition: "Promo16x9",
    props: {},
    outputs: [{ name: "termx-promo-40s-16x9", sound: true }],
    poster: 35.5,
  },
};

const run = (command, list) => execFileSync(command, list, { stdio: "inherit", cwd: here });

function duration(file) {
  return Number(
    execFileSync(
      "ffprobe",
      ["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", file],
      { encoding: "utf8" },
    ),
  );
}

function report(file) {
  const size = statSync(file).size / (1024 * 1024);
  console.log(`  ${file}  ${size.toFixed(1)} MiB`);
}

// The end card reads the icon of the app as it is now, so that a new icon
// needs only a new render.
mkdirSync(join(here, "public", "brand"), { recursive: true });
copyFileSync(ICON_SOURCE, join(here, "public", "brand", "icon.svg"));

for (const name of wanted) {
  if (!(name in TARGETS))
    throw new Error(`unknown target ${name}: ${Object.keys(TARGETS).join(", ")}`);
}
mkdirSync(OUT, { recursive: true });
const work = join(OUT, "work");
mkdirSync(work, { recursive: true });

for (const [name, target] of Object.entries(TARGETS)) {
  if (wanted.length > 0 && !wanted.includes(name)) continue;
  if (target.props.sound !== false && !existsSync(join(here, "public", "audio"))) {
    throw new Error("no sound yet: run `pnpm audio` first");
  }
  const suffix = SCALE === 1 ? "" : `-${String(SCALE)}x`;
  const master = join(work, `${name}${suffix}.mov`);
  console.log(`${name}: rendering ${target.composition}`);
  run(REMOTION, [
    "render",
    target.composition,
    master,
    "--codec=prores",
    "--prores-profile=hq",
    `--scale=${String(SCALE)}`,
    `--props=${JSON.stringify(target.props)}`,
    "--log=warn",
  ]);
  for (const output of target.outputs) {
    const mp4 = join(OUT, `${output.name}${suffix}.mp4`);
    const audio = output.sound ? ["-c:a", "aac", "-b:a", "192k"] : ["-an"];
    run("ffmpeg", [
      ...["-y", "-loglevel", "error", "-i", master],
      ...["-c:v", "libx264", "-preset", "slow", "-crf", "17", "-tune", "film"],
      ...["-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709"],
      ...["-color_trc", "bt709", "-movflags", "+faststart"],
      ...audio,
      mp4,
    ]);
    report(mp4);
    if (WEBM) {
      const webm = join(OUT, `${output.name}${suffix}.webm`);
      const opus = output.sound ? ["-c:a", "libopus", "-b:a", "160k"] : ["-an"];
      run("ffmpeg", [
        ...["-y", "-loglevel", "error", "-i", master],
        ...["-c:v", "libvpx-vp9", "-crf", "24", "-b:v", "0", "-row-mt", "1", "-pix_fmt", "yuv420p"],
        ...opus,
        webm,
      ]);
      report(webm);
    }
  }
  const base = `${target.outputs[0].name.replace(/-sound$/, "")}${suffix}`;
  const poster = join(OUT, `${base}-poster.png`);
  run("ffmpeg", [
    ...["-y", "-loglevel", "error", "-ss", String(target.poster), "-i", master],
    ...["-frames:v", "1", poster],
  ]);
  report(poster);
  // A contact sheet: 12 frames, evenly through the piece.
  const seconds = duration(master);
  const sheet = join(OUT, `${base}-contact.png`);
  const every = seconds / 12;
  run("ffmpeg", [
    ...["-y", "-loglevel", "error", "-i", master],
    ...["-vf", `fps=1/${every.toFixed(4)},scale=640:-1,tile=4x3:padding=8:margin=8:color=0x0b0c0e`],
    ...["-frames:v", "1", sheet],
  ]);
  report(sheet);
}

if (!KEEP) rmSync(work, { recursive: true, force: true });
