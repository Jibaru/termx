import "@testing-library/jest-dom/vitest";

import { clearMocks } from "@tauri-apps/api/mocks";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

import { highlightingIdle } from "../filePreview/highlight";
import { resetFrontendLogLimit } from "../lib/ipc";

afterEach(() => {
  cleanup();
  clearMocks();
  resetFrontendLogLimit();
});

// A preview loads highlight.js and its languages on first use, without the
// test waiting for it. Cold, on a busy machine, such an import took longer
// than the test, and finished after the environment of the file was gone
// ("document is not defined"). Every test waits here for what it started.
afterEach(async () => {
  await highlightingIdle();
}, 60_000);
