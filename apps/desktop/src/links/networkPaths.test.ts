import { describe, expect, it, vi } from "vitest";

import { findPathCandidates, parseFileUri } from "./pathDetection";
import { canonicalPath, isNetworkPath, isRemoteFileUri } from "./networkPaths";
import { PathResolver } from "./pathResolver";

/** Ways of naming a share on another machine, or a device, as text can spell them. */
const HOSTILE = [
  "\\\\attacker.example\\share\\x.txt",
  "\\\\attacker\\share",
  "//attacker.example/share/x.txt",
  "/\\attacker\\share\\x.png",
  "\\/attacker/share/x.png",
  "/%5Cattacker%5Cshare%5Cx.png",
  "%5C%5Cattacker%5Cshare%5Cx.png",
  "/%255Cattacker%255Cshare",
  "%2F%2Fattacker%2Fshare",
  "\\\\?\\UNC\\attacker\\share\\x",
  "\\\\?\\C:\\x.txt",
  "\\\\.\\pipe\\x",
  "\\\\.\\PhysicalDrive0",
  "\\??\\UNC\\attacker\\share",
  "//?/UNC/attacker/share",
  "/net/attacker/share/x.txt",
  "/NET/attacker",
  "/Network/attacker/share",
  "/network",
];

describe("paths on other machines", () => {
  it.each(HOSTILE)("are recognised however they are spelled: %s", (path) => {
    expect(isNetworkPath(path)).toBe(true);
  });

  it.each([
    "/Users/me/a.txt",
    "C:\\Users\\me\\a.txt",
    "src/a.ts",
    "./a",
    "~/a",
    "/Volumes/Backup/a.txt",
    "/networks/a.txt",
    "a%20b.txt",
  ])("leave local paths alone: %s", (path) => {
    expect(isNetworkPath(path)).toBe(false);
  });

  it("are decoded and their separators unified before they are checked", () => {
    expect(canonicalPath("/%5Ca%5Cb")).toBe("//a/b");
    expect(canonicalPath("a\\b")).toBe("a/b");
    expect(canonicalPath("%E0%A4%A")).toBe("%E0%A4%A");
  });

  it.each(HOSTILE)("are never a candidate when a program prints them: %s", (path) => {
    for (const line of [path, `see ${path} now`, `"${path}"`, `(${path}:12)`]) {
      expect(
        findPathCandidates(line).flatMap((candidate) => candidate.paths),
        line,
      ).toEqual([]);
    }
  });

  it.each([
    "file://attacker.example/share/x.txt",
    "file:////attacker/share/x.txt",
    "file://///attacker/share",
    "file:///%5C%5Cattacker%5Cshare",
    "file:///%5Cattacker%5Cshare",
    "file://%61ttacker/share",
    "file:///net/attacker/x",
  ])("are refused as file:// URIs: %s", (uri) => {
    expect(isRemoteFileUri(uri) || parseFileUri(uri) === null).toBe(true);
    expect(parseFileUri(uri)).toBeNull();
    expect(findPathCandidates(`open ${uri}`)).toEqual([]);
  });

  it("are never sent to the Rust side, whoever asks", async () => {
    const resolvePaths = vi.fn(() => Promise.resolve([]));
    const resolver = new PathResolver(resolvePaths, { batchDelayMs: 0 });

    const answers = await resolver.resolve("s1", [...HOSTILE, "file://attacker/x"]);

    expect(resolvePaths).not.toHaveBeenCalled();
    expect([...answers.values()].every((answer) => answer === null)).toBe(true);
  });
});
