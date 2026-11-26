// Playwright's runner for the preview harness (6F Task 20): one worker, three shells: headless
// Chromium (SwiftShader-backed WebGPU on Linux), Electron's default build, and Electron with the
// release's open-codecs ffmpeg swapped in (Decision 29). Browsers live outside the repository
// (`PLAYWRIGHT_BROWSERS_PATH`); nothing downloaded is ever committed.
import { defineConfig } from "@playwright/test";
import { join } from "node:path";
import { checkoutTarget } from "../../../scripts/fetch-electron-ffmpeg.mjs";
import type { HarnessOptions } from "./fixtures.ts";

export default defineConfig<HarnessOptions>({
  testDir: "./specs",
  timeout: 420_000,
  expect: { timeout: 30_000 },
  workers: 1,
  fullyParallel: false,
  retries: 0,
  reporter: [["list"]],
  // `FIN_PREVIEW_TARGET`, else this checkout's part of the cache root (scripts/cache-root.mjs),
  // never inside the checkout: Playwright empties it when it starts.
  outputDir: join(checkoutTarget(), "harness-results"),
  projects: [
    { name: "chromium", use: { shell: "chromium" } },
    { name: "electron", use: { shell: "electron" } },
    { name: "electron-open-codecs", use: { shell: "electron-open-codecs" } },
  ],
});
