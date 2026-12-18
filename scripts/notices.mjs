// Writes THIRD_PARTY_NOTICES.md: the licences of the Rust crates compiled
// into termx and termx-cli, from cargo-about (configured in about.toml), of
// the npm packages bundled into the frontend (scripts/npm-licenses.mjs), and
// of the fonts bundled with it (apps/desktop/src/assets/fonts), and of the
// marks of third parties (assets/third-party-marks).
//
//   pnpm notices           write the file again
//   pnpm notices --check   fail if the file is not up to date
//
// Needs cargo-about (`cargo install cargo-about --locked`, the version in
// .github/workflows/licenses.yml) and the JavaScript dependencies installed.
// See "Dependencies and licences" in CONTRIBUTING.md.
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import * as npm from "./npm-licenses.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const output = join(root, "THIRD_PARTY_NOTICES.md");

function run(command, args) {
  const result = spawnSync(command, args, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 256 << 20,
    stdio: ["ignore", "pipe", "inherit"],
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    console.error(`${command} ${args.join(" ")} failed`);
    process.exit(result.status ?? 1);
  }
  return result.stdout;
}

function rust() {
  // Offline, so that the texts come from the crates only and not from the
  // ClearlyDefined service: the output then only changes with Cargo.lock.
  run("cargo", ["fetch", "--locked"]);
  const about = JSON.parse(
    run("cargo", ["about", "generate", "--frozen", "--workspace", "--fail", "--format", "json"]),
  );
  // The crates of the workspace are termx itself: MIT, see LICENSE.
  const thirdParty = (pkg) => pkg.source !== null;
  const crates = about.crates
    .map((entry) => entry.package)
    .filter(thirdParty)
    .sort((a, b) => compare(a.name, b.name) || compare(a.version, b.version));
  const entries = about.licenses.flatMap((licence) =>
    licence.used_by
      .map((use) => use.crate)
      .filter(thirdParty)
      .map((pkg) => ({
        title: licence.id,
        user: `${pkg.name} ${pkg.version}`,
        text: licence.text,
      })),
  );
  return [
    "## Rust crates",
    "",
    "Compiled into the desktop application and `termx-cli`, for the platforms",
    "termx is released for. Each crate is listed with the licence it declares.",
    "Where a crate offers a choice of licences, the first it offers in the",
    "order of `accepted` in about.toml (MIT, then Apache-2.0, and so on)",
    "applies, and its text is the one below. Each identical text is given",
    "once. Crates that ship no licence file are given the standard text of",
    "their licence.",
    "",
    "### Crates",
    "",
    "| Crate | Version | Licence |",
    "| ----- | ------- | ------- |",
    ...crates.map((pkg) => `| ${pkg.name} | ${pkg.version} | ${pkg.license ?? "see below"} |`),
    "",
    "### Licence texts",
    "",
    npm.renderTexts(npm.groupTexts(entries)),
  ].join("\n");
}

const compare = (a, b) => a.localeCompare(b, "en", { numeric: true });

// The fonts in apps/desktop/src/assets/fonts, each in its folder with its
// licence (OFL.txt). Their files come from what is named here, at these
// versions; they are copied, not installed.
const FONTS = [
  { folder: "inter", name: "Inter", from: "@fontsource-variable/inter 5.3.1" },
  {
    folder: "jetbrains-mono",
    name: "JetBrains Mono",
    from: "@fontsource-variable/jetbrains-mono 5.3.1; arrows, box drawing and blocks subset from the JetBrains Mono 2.304 release",
  },
];

function fonts() {
  const dir = join(root, "apps", "desktop", "src", "assets", "fonts");
  return [
    "## Fonts",
    "",
    "Bundled into the frontend of the desktop application, as the fonts of",
    "the window and of the terminal on Windows and Linux: subsets of their",
    "variable versions (latin and latin-ext; for JetBrains Mono, also its",
    "arrows, box drawing and blocks), as woff2.",
    "",
    "| Font | From | Licence |",
    "| ---- | ---- | ------- |",
    ...FONTS.map((font) => `| ${font.name} | ${font.from} | OFL-1.1 |`),
    "",
    ...FONTS.flatMap((font) => [
      `### ${font.name}`,
      "",
      "```text",
      readFileSync(join(dir, font.folder, "OFL.txt"), "utf8").trimEnd(),
      "```",
      "",
    ]),
  ].join("\n");
}

// The marks of coding agents in assets/third-party-marks, each used with the
// written permission of its owner and under the terms it gave (see the README
// of that folder): `{ id, name, owner, terms }`. None yet.
const MARKS = [];

function marks() {
  return [
    "## Third-party marks",
    "",
    "termx names the coding agents it works with only to identify compatible",
    "software. Their marks are not covered by its MIT License: any mark added",
    "in the future will be used only with the written permission of its",
    "owner, under the terms it gave (see assets/third-party-marks/README.md).",
    "termx is an independent project and is not affiliated with or endorsed",
    "by Anthropic, OpenAI, Google, GitHub, Microsoft, Anomaly, Charm,",
    "Earendil, Amp Inc., Anysphere, Block or the Linux Foundation. Product",
    "names are used only to identify compatible software. All trademarks",
    "belong to their owners.",
    "",
    ...(MARKS.length === 0
      ? ["No mark is bundled: termx shows each agent by its name."]
      : [
          "| Mark | Owner | Terms |",
          "| ---- | ----- | ----- |",
          ...MARKS.map((mark) => `| ${mark.name} | ${mark.owner} | ${mark.terms} |`),
        ]),
    "",
  ].join("\n");
}

const contents = `${[
  "<!-- Written by `pnpm notices`: do not edit by hand. -->",
  "",
  "# Third-party notices",
  "",
  "termx is distributed under the MIT License (see LICENSE). It includes the",
  "third-party software listed below, which is distributed under the licences",
  "reproduced here. The source code of each crate is available from",
  "crates.io, and of each npm package from npmjs.com, under its name and",
  "version.",
  "",
  rust(),
  npm.notices(npm.collect()),
  fonts(),
  marks(),
].join("\n")}`.replace(/\n+$/, "\n");

if (process.argv.includes("--check")) {
  let current = "";
  try {
    current = readFileSync(output, "utf8");
  } catch {
    // Missing: not up to date.
  }
  if (current !== contents) {
    console.error("THIRD_PARTY_NOTICES.md is not up to date: run `pnpm notices` and commit it.");
    process.exit(1);
  }
  console.log("THIRD_PARTY_NOTICES.md is up to date.");
} else {
  writeFileSync(output, contents);
  console.log("Wrote THIRD_PARTY_NOTICES.md.");
}
