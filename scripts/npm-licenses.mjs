// The licences of the npm packages bundled into the frontend: the
// production dependencies of apps/desktop, as installed by pnpm.
//
//   node scripts/npm-licenses.mjs            check them against the allowlist
//   node scripts/npm-licenses.mjs --notices  print their part of THIRD_PARTY_NOTICES.md
//
// `pnpm licenses:check` runs the first, `pnpm notices` uses the second. See
// "Dependencies and licences" in CONTRIBUTING.md. No dependencies of its own:
// it reads what `pnpm install` put in node_modules.
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));

// Permissive licences only, as for the Rust crates in deny.toml (which also
// allows MPL-2.0 and a few others no npm package of ours uses yet).
export const ALLOWED = new Set([
  "0BSD",
  "Apache-2.0",
  "BlueOak-1.0.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "CC0-1.0",
  "ISC",
  "MIT",
  "Unlicense",
  "Zlib",
]);

// Type declarations are production dependencies of some packages, but no
// code of theirs reaches the bundle: they are checked, not listed.
const typesOnly = (name) => name.startsWith("@types/");

// LICENSE.spdx (in the Tauri plugins) is an SPDX document, not a licence.
const licenceFile = /^(licen[cs]e|copying|notice)([-._].*)?$/i;
const notLicenceText = /\.spdx$/i;

/** The production packages of apps/desktop: name, version, licence, files. */
export function collect() {
  const output = execFileSync(
    "pnpm",
    ["--filter", "@termx/desktop", "licenses", "list", "--prod", "--json"],
    { cwd: root, encoding: "utf8", shell: process.platform === "win32", maxBuffer: 64 << 20 },
  );
  const packages = [];
  for (const entries of Object.values(JSON.parse(output))) {
    for (const entry of entries) {
      for (const path of entry.paths) {
        const manifest = JSON.parse(readFileSync(join(path, "package.json"), "utf8"));
        const files = readdirSync(path)
          .filter((file) => licenceFile.test(file) && !notLicenceText.test(file))
          .sort()
          .map((file) => ({ file, text: readFileSync(join(path, file), "utf8") }));
        packages.push({
          name: entry.name,
          version: manifest.version,
          license: entry.license,
          files,
        });
      }
    }
  }
  return packages.sort((a, b) => compare(a.name, b.name) || compare(a.version, b.version));
}

/** The packages whose licence is not allowed, with the reason. */
export function violations(packages) {
  const found = [];
  for (const pkg of packages) {
    let allowed;
    try {
      allowed = satisfies(parse(pkg.license ?? ""));
    } catch {
      allowed = false;
    }
    if (!allowed) found.push(`${pkg.name}@${pkg.version}: ${pkg.license ?? "no licence"}`);
  }
  return found;
}

// A small reader of SPDX expressions: identifiers, `WITH`, `AND`, `OR` and
// parentheses. `WITH` exceptions are only allowed when listed whole in
// ALLOWED.
function parse(expression) {
  const tokens = expression.match(/\(|\)|[^\s()]+/g) ?? [];
  let at = 0;
  const peek = () => tokens[at];
  const next = () => tokens[at++];
  function or() {
    const terms = [and()];
    while (peek()?.toUpperCase() === "OR") (next(), terms.push(and()));
    return terms.length === 1 ? terms[0] : { or: terms };
  }
  function and() {
    const terms = [atom()];
    while (peek()?.toUpperCase() === "AND") (next(), terms.push(atom()));
    return terms.length === 1 ? terms[0] : { and: terms };
  }
  function atom() {
    const token = next();
    if (token === "(") {
      const inner = or();
      if (next() !== ")") throw new Error(`unbalanced: ${expression}`);
      return inner;
    }
    if (!token || token === ")") throw new Error(`invalid: ${expression}`);
    if (peek()?.toUpperCase() === "WITH") {
      next();
      return { id: `${token} WITH ${next()}` };
    }
    return { id: token };
  }
  const tree = or();
  if (at !== tokens.length) throw new Error(`invalid: ${expression}`);
  return tree;
}

function satisfies(node) {
  if (node.or) return node.or.some(satisfies);
  if (node.and) return node.and.every(satisfies);
  return ALLOWED.has(node.id);
}

const compare = (a, b) => a.localeCompare(b, "en", { numeric: true });

/** Line endings, trailing spaces and blank lines at the ends, made uniform. */
export function normalize(text) {
  return text
    .replace(/\r\n?/g, "\n")
    .split("\n")
    .map((line) => line.trimEnd())
    .join("\n")
    .replace(/^\n+|\n+$/g, "");
}

/**
 * Markdown for a list of licence texts, each given once with everything that
 * uses it: `groups` is [{ title, users: ["name version"], text }].
 */
export function renderTexts(groups) {
  return groups
    .map(({ title, users, text }) => {
      const longest = Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
      const fence = "`".repeat(Math.max(3, longest + 1));
      return [
        `#### ${title}`,
        "",
        `Used by: ${users.join(", ")}.`,
        "",
        `${fence}text`,
        text,
        fence,
        "",
      ].join("\n");
    })
    .join("\n");
}

/** Groups identical texts: `entries` is [{ title, user, text }]. */
export function groupTexts(entries) {
  const groups = new Map();
  for (const { title, user, text } of entries) {
    const body = normalize(text);
    const key = `${title}\0${body}`;
    if (!groups.has(key)) groups.set(key, { title, users: [], text: body });
    const group = groups.get(key);
    if (!group.users.includes(user)) group.users.push(user);
  }
  return [...groups.values()]
    .map((group) => ({ ...group, users: group.users.sort(compare) }))
    .sort((a, b) => compare(a.title, b.title) || compare(a.users[0], b.users[0]));
}

// The licence a file holds: the one its name gives for a package under a
// choice of licences (LICENSE-MIT), else the one the package declares.
function fileTitle(file, license) {
  if (/^notice/i.test(file)) return `NOTICE (${license})`;
  const suffix = file
    .replace(/^licen[cs]e[-._]?/i, "")
    .replace(/\.(md|txt)$/i, "")
    .toLowerCase();
  const ids = (license ?? "").match(/[^\s()]+/g) ?? [];
  const named = suffix && ids.find((id) => id.toLowerCase().startsWith(suffix));
  return named || license;
}

/** The npm part of THIRD_PARTY_NOTICES.md. */
export function notices(packages) {
  const listed = packages.filter((pkg) => !typesOnly(pkg.name));
  const rows = listed.map((pkg) => `| ${pkg.name} | ${pkg.version} | ${pkg.license} |`);
  const entries = [];
  const missing = [];
  for (const pkg of listed) {
    const user = `${pkg.name} ${pkg.version}`;
    if (pkg.files.length === 0) missing.push(user);
    for (const { file, text } of pkg.files) {
      entries.push({ title: fileTitle(file, pkg.license), user, text });
    }
  }
  const lines = [
    "## npm packages",
    "",
    "Bundled into the frontend of the desktop application: the production",
    "dependencies of `apps/desktop`. Each package is listed with the licence",
    "it declares; the licence and notice files it ships follow, each identical",
    "text once.",
    "",
    "### Packages",
    "",
    "| Package | Version | Licence |",
    "| ------- | ------- | ------- |",
    ...rows,
    "",
    "### Licence texts",
    "",
  ];
  if (missing.length > 0) {
    lines.push(
      `These packages include no licence text: ${missing.join(", ")}.`,
      "They are under the licence listed for them above, whose standard text",
      "is given with the Rust crates.",
      "",
    );
  }
  return `${lines.join("\n")}\n${renderTexts(groupTexts(entries))}`;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const packages = collect();
  if (process.argv.includes("--notices")) {
    process.stdout.write(notices(packages));
  } else {
    const found = violations(packages);
    if (found.length > 0) {
      console.error("npm packages with a licence outside the allowlist:");
      for (const line of found) console.error(`  ${line}`);
      console.error(`Allowed: ${[...ALLOWED].join(", ")}. See CONTRIBUTING.md.`);
      process.exit(1);
    }
    console.log(`${packages.length} npm packages, all under allowed licences.`);
  }
}
