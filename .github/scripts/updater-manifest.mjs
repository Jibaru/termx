#!/usr/bin/env node
// Writes `latest.json`, the manifest the updater of termx reads from the
// latest GitHub Release (`plugins.updater.endpoints` in tauri.conf.json),
// from the installers of a release and their signatures.
//
// Usage: node updater-manifest.mjs <assets dir> <version> [repository]
//
// The assets are named as the release workflow names them. Each platform
// the updater knows points at the artefact termx installs there:
//
//   darwin-aarch64, darwin-x86_64         termx_<v>_<arch>.app.tar.gz
//   windows-x86_64, windows-x86_64-nsis   termx_<v>_x64-setup.exe
//   windows-x86_64-msi                    termx_<v>_x64_en-US.msi
//   linux-x86_64, linux-x86_64-appimage   termx_<v>_amd64.AppImage
//
// The `.deb` has no entry: termx installed from it links to the release
// instead of installing it (see src-tauri/src/updates.rs). Fails when a
// platform or a signature is missing, so that a release never ships a
// manifest that leaves some users without updates.

import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [dir, version, repository = "Jibaru/termx"] = process.argv.slice(2);
if (!dir || !version) {
  console.error("usage: updater-manifest.mjs <assets dir> <version> [repository]");
  process.exit(2);
}

const files = new Set(readdirSync(dir));
const platforms = {
  "darwin-aarch64": `termx_${version}_aarch64.app.tar.gz`,
  "darwin-x86_64": `termx_${version}_x64.app.tar.gz`,
  "windows-x86_64": `termx_${version}_x64-setup.exe`,
  "windows-x86_64-nsis": `termx_${version}_x64-setup.exe`,
  "windows-x86_64-msi": `termx_${version}_x64_en-US.msi`,
  "linux-x86_64": `termx_${version}_amd64.AppImage`,
  "linux-x86_64-appimage": `termx_${version}_amd64.AppImage`,
};

// The signature as the updater reads it: one line of base64 that decodes to
// a minisign signature. A file written on Windows may end in CRLF or start
// with a byte order mark, neither of which belongs in the manifest.
function readSignature(file) {
  const text = readFileSync(join(dir, file), "utf8")
    .replace(/^﻿/, "")
    .replace(/[\r\n]/g, "");
  const decoded = Buffer.from(text, "base64").toString("utf8");
  if (!/^[A-Za-z0-9+/]+={0,2}$/.test(text) || !decoded.startsWith("untrusted comment:")) {
    return null;
  }
  return text;
}

const missing = [];
const invalid = [];
const entries = {};
for (const [platform, asset] of Object.entries(platforms)) {
  if (!files.has(asset) || !files.has(`${asset}.sig`)) {
    missing.push(`${platform}: ${asset}${files.has(asset) ? ".sig" : ""}`);
    continue;
  }
  const signature = readSignature(`${asset}.sig`);
  if (signature === null) {
    invalid.push(`${asset}.sig`);
    continue;
  }
  entries[platform] = {
    signature,
    url: `https://github.com/${repository}/releases/download/v${version}/${asset}`,
  };
}
if (missing.length > 0) {
  console.error(`::error::missing from the release: ${missing.join(", ")}`);
}
if (invalid.length > 0) {
  console.error(`::error::not a signature of the updater: ${[...new Set(invalid)].join(", ")}`);
}
if (missing.length > 0 || invalid.length > 0) {
  process.exit(1);
}

const manifest = {
  version,
  notes: `https://github.com/${repository}/releases/tag/v${version}`,
  pub_date: new Date().toISOString().replace(/\.\d{3}Z$/, "Z"),
  platforms: entries,
};
writeFileSync(join(dir, "latest.json"), `${JSON.stringify(manifest, null, 2)}\n`);
console.log(JSON.stringify({ ...manifest, platforms: Object.keys(entries) }, null, 2));
