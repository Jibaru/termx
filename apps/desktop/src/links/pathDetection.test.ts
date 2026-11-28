import { describe, expect, it } from "vitest";

import {
  findPathCandidates,
  looksLikePath,
  MAX_CANDIDATES_PER_LINE,
  MAX_LINE_LENGTH,
  parseFileUri,
} from "./pathDetection";

/** What a line yields: the text of each link, and what is asked about. */
function detect(line: string) {
  return findPathCandidates(line).map((candidate) => ({
    text: line.slice(candidate.start, candidate.end),
    paths: candidate.paths,
    ...(candidate.line === undefined ? {} : { line: candidate.line }),
    ...(candidate.column === undefined ? {} : { column: candidate.column }),
  }));
}

describe("finding paths in a line", () => {
  it.each([
    // Relative, and from somewhere.
    ["Updated src/lib/ipc.ts", "src/lib/ipc.ts", "src/lib/ipc.ts"],
    ["see ./run.sh", "./run.sh", "./run.sh"],
    ["see ../other/x.md now", "../other/x.md", "../other/x.md"],
    [
      "config in ~/.config/termx/config.toml",
      "~/.config/termx/config.toml",
      "~/.config/termx/config.toml",
    ],
    ["wrote /Users/me/project/a.txt", "/Users/me/project/a.txt", "/Users/me/project/a.txt"],
    ["a folder: src/components/", "src/components/", "src/components/"],
    // Windows.
    ["at C:\\Users\\me\\a.txt", "C:\\Users\\me\\a.txt", "C:\\Users\\me\\a.txt"],
    ["at C:/Users/me/a.txt", "C:/Users/me/a.txt", "C:/Users/me/a.txt"],
    ["src\\a.ts changed", "src\\a.ts", "src\\a.ts"],
    // Bare names.
    ["Edited README.md", "README.md", "README.md"],
    ["and x.py too", "x.py", "x.py"],
    ["copy .env.example", ".env.example", ".env.example"],
    ["see Makefile", "Makefile", "Makefile"],
  ])("finds the path in %j", (line, text, path) => {
    expect(detect(line)).toEqual([{ text, paths: [path] }]);
  });

  it.each([
    ["src/a.ts:12", "src/a.ts:12", { line: 12 }],
    ["src/a.ts:12:5", "src/a.ts:12:5", { line: 12, column: 5 }],
    ["src/a.ts(12,5): error TS2322", "src/a.ts(12,5)", { line: 12, column: 5 }],
    ["src/a.ts(12)", "src/a.ts(12)", { line: 12 }],
    ["src/a.ts#L40", "src/a.ts#L40", { line: 40 }],
    ["  --> src/main.rs:3:9", "src/main.rs:3:9", { line: 3, column: 9 }],
    ["/abs/a.ts:7:1: warning", "/abs/a.ts:7:1", { line: 7, column: 1 }],
    ["C:\\x\\a.ts:4", "C:\\x\\a.ts:4", { line: 4 }],
  ])("reads the line and column of %j", (line, text, position) => {
    const [found] = detect(line);
    expect(found).toMatchObject({ text, ...position });
    expect(found?.paths[0]).toBe(text.replace(/(:\d+)+$|\(\d+(,\d+)?\)$|#L\d+$/, ""));
  });

  it("reads a Python traceback", () => {
    expect(detect('  File "/srv/app/main.py", line 42, in handler')).toEqual([
      { text: '/srv/app/main.py", line 42', paths: ["/srv/app/main.py"], line: 42 },
    ]);
    expect(detect('  File "my app/main.py", line 3, in <module>')[0]).toMatchObject({
      paths: ["my app/main.py"],
      line: 3,
    });
  });

  it("reads file:// URIs, decoded", () => {
    expect(detect("open file:///Users/me/a%20b.txt now")).toEqual([
      { text: "file:///Users/me/a%20b.txt", paths: ["/Users/me/a b.txt"] },
    ]);
    expect(detect("file:///C:/x/a.ts#L3")[0]).toMatchObject({ paths: ["C:/x/a.ts"], line: 3 });
  });

  it.each([
    ["(src/a.ts)", "src/a.ts"],
    ["[src/a.ts]", "src/a.ts"],
    ["{src/a.ts}", "src/a.ts"],
    ["<src/a.ts>", "src/a.ts"],
    ['"src/a.ts"', "src/a.ts"],
    ["'src/a.ts'", "src/a.ts"],
    ["`src/a.ts`", "src/a.ts"],
    ["**src/a.ts**", "src/a.ts"],
    ["Done with src/a.ts.", "src/a.ts"],
    ["src/a.ts, src/b.ts; and", "src/a.ts"],
    ["Is it src/a.ts?", "src/a.ts"],
    ["Error in src/a.ts: missing", "src/a.ts"],
    ["[the file](docs/a.md)", "docs/a.md"],
    ["at Object.<anonymous> (/app/x.js:10:15)", "/app/x.js:10:15"],
    ["│ src/a.ts │", "src/a.ts"],
    ["--out=dist/app.js", "dist/app.js"],
  ])("strips what surrounds %j", (line, text) => {
    expect(detect(line)[0]?.text).toBe(text);
  });

  it.each([
    ["⏺ Edit(src/foo.ts)", "src/foo.ts", {}],
    ["⏺ Read(apps/desktop/src/lib/ipc.ts)", "apps/desktop/src/lib/ipc.ts", {}],
    ["⏺ Write(README.md)", "README.md", {}],
    ["⏺ Update(src/links/pathDetection.ts)", "src/links/pathDetection.ts", {}],
    ["  ⎿  Read(src/foo.ts:12)", "src/foo.ts:12", { line: 12 }],
    ["FAILED tests/test_api.py::test_login - AssertionError", "tests/test_api.py::test_login", {}],
    [
      "tests/test_api.py::TestAuth::test_login[admin] PASSED",
      "tests/test_api.py::TestAuth::test_login[admin]",
      {},
    ],
    [
      "src/foo.ts:12:5 - error TS2322: Type 'string' is not assignable",
      "src/foo.ts:12:5",
      { line: 12, column: 5 },
    ],
    ["  --> src/main.rs:4:9", "src/main.rs:4:9", { line: 4, column: 9 }],
    ["./main.go:12:3: undefined: foo", "./main.go:12:3", { line: 12, column: 3 }],
    ["file.go:12:3: syntax error", "file.go:12:3", { line: 12, column: 3 }],
    ["Look at `src/foo.ts` and `src/bar.ts:3`", "src/foo.ts", {}],
  ])("reads the lines of Claude Code and the tools: %j", (line, text, position) => {
    const [found] = detect(line);
    expect(found?.text).toBe(text);
    expect(found).toMatchObject(position);
    expect(found?.paths[0]).not.toMatch(/::|\(|\)$|:\d+$/);
  });

  it("keeps a tool name that is part of the path", () => {
    expect(detect("Makefile(12)")[0]).toMatchObject({ paths: ["Makefile"], line: 12 });
    expect(detect("Edit(nothing here)")).toEqual([]);
  });

  it("keeps brackets that belong to the path", () => {
    expect(detect("app/[id]/page.tsx")[0]?.text).toBe("app/[id]/page.tsx");
    expect(detect("src/(group)/a.ts")[0]?.text).toBe("src/(group)/a.ts");
  });

  it("finds quoted paths with spaces when they start from somewhere", () => {
    expect(detect('wrote "/Users/me/My Documents/a.txt" ok')).toEqual([
      { text: "/Users/me/My Documents/a.txt", paths: ["/Users/me/My Documents/a.txt"] },
    ]);
    expect(detect('"C:\\Program Files\\x\\a.txt":3')[0]).toMatchObject({ line: 3 });
    // An apostrophe is no quote.
    expect(detect("it's a/b c's")).toEqual([{ text: "a/b", paths: ["a/b"] }]);
  });

  it("also tries the sides of a Git diff and Claude Code's mentions without their prefix", () => {
    expect(detect("+++ b/src/a.ts")[0]?.paths).toEqual(["b/src/a.ts", "src/a.ts"]);
    expect(detect("--- a/README.md")[0]?.paths).toEqual(["a/README.md", "README.md"]);
    expect(detect("look at @src/a.ts")[0]?.paths).toEqual(["@src/a.ts", "src/a.ts"]);
  });

  it("finds several paths, in order", () => {
    expect(detect("M src/a.ts and src/b.ts:3").map((each) => each.text)).toEqual([
      "src/a.ts",
      "src/b.ts:3",
    ]);
  });

  it.each([
    ["version 1.2.3"],
    ["v1.2.3-beta.1"],
    ["at 12:30"],
    ["12:30:45"],
    ["3/4 done"],
    ["on 1/2/2024"],
    ["pi is 3.14"],
    ["took 12.5ms"],
    ["100.0%"],
    ["https://example.com/a/b.html"],
    ["see http://localhost:3000/api"],
    ["ssh://git@github.com/x/y.git"],
    ["mail me@example.com"],
    ["src/**/*.ts"],
    ["what?"],
    ["e.g. this, i.e. that"],
    ["…/components/Thing.tsx"],
    ["//comment"],
    ["a//b"],
    ["localhost:3000"],
    ["..."],
    ["plain words only"],
  ])("finds nothing in %j", (line) => {
    expect(detect(line)).toEqual([]);
  });

  it("gives up on very long lines and takes a few candidates per line", () => {
    expect(findPathCandidates(`${"x".repeat(MAX_LINE_LENGTH)} src/a.ts`)).toEqual([]);
    const many = Array.from({ length: 30 }, (_, index) => `src/f${String(index)}.ts`).join(" ");
    expect(findPathCandidates(many)).toHaveLength(MAX_CANDIDATES_PER_LINE);
  });

  it("gives offsets into the line it was given", () => {
    const line = "  x src/a.ts:3 y";
    const [found] = findPathCandidates(line);
    expect(found).toMatchObject({ start: 4, end: 14 });
  });
});

describe("what looks like a path", () => {
  it("needs a letter, and a separator or a real extension", () => {
    expect(looksLikePath("a.ts")).toBe(true);
    expect(looksLikePath("ab.c")).toBe(true);
    expect(looksLikePath("e.g")).toBe(false);
    expect(looksLikePath("notes")).toBe(false);
    expect(looksLikePath("1.2")).toBe(false);
    expect(looksLikePath("/")).toBe(false);
    expect(looksLikePath("x".repeat(2000))).toBe(false);
  });
});

describe("file URIs", () => {
  it("are local only", () => {
    expect(parseFileUri("file://localhost/etc/hosts")).toEqual({ path: "/etc/hosts" });
    expect(parseFileUri("file://server/share/a")).toBeNull();
    expect(parseFileUri("file:///a%ZZ")).toBeNull();
    expect(parseFileUri("file:///x/a.ts:3:4")).toEqual({ path: "/x/a.ts", line: 3, column: 4 });
  });
});
