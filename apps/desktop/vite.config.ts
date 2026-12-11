import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// Settings follow the Tauri guide for Vite: https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [react()],
  // Keep Rust compiler errors visible when running `tauri dev`.
  clearScreen: false,
  server: {
    // Must match `build.devUrl` in src-tauri/tauri.conf.json.
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    // Tauri uses Chromium on Windows and WebKit on macOS and Linux.
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari13",
    minify: process.env.TAURI_ENV_DEBUG ? false : "oxc",
    sourcemap: Boolean(process.env.TAURI_ENV_DEBUG),
  },
  test: {
    environment: "happy-dom",
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    // The theme tests read the tokens of the stylesheet and the fonts, the
    // glyph tests the motion of theirs, and windowAppearance.test.ts the
    // rules of styles/window.css, and the contrast tests the switch and the
    // focus rings of styles/dialogs.css.
    css: { include: [/styles\.css/, /fonts\.css/, /glyphs\.css/, /window\.css/, /dialogs\.css/] },
  },
});
