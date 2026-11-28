// The Electron shell of the harness (6F Decision 29: harness-only, never shipped). One hidden
// window loads the harness page from `FIN_HARNESS_URL`; nothing else runs here. The runner
// (fixtures.ts) reads `globalThis.__finHarness` through `ElectronApplication.evaluate`.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { app, BrowserWindow } from "electron";

const url = process.env.FIN_HARNESS_URL;
if (!url) throw new Error("FIN_HARNESS_URL is not set");

// The same flags as the Chromium rows: WebGPU over SwiftShader where there is no GPU.
// A profile of this launch only: nothing (GPU cache, code cache) carries over from an earlier run.
if (process.env.FIN_HARNESS_USER_DATA) app.setPath("userData", process.env.FIN_HARNESS_USER_DATA);
app.commandLine.appendSwitch("enable-unsafe-webgpu");
if (process.platform === "linux" || process.env.FIN_HARNESS_SWIFTSHADER === "1") {
  app.commandLine.appendSwitch("use-webgpu-adapter", "swiftshader");
  // A WebGPU canvas needs Vulkan and ANGLE on SwiftShader there (6F Task 9; fixtures.ts `gpuArgs`).
  app.commandLine.appendSwitch("enable-features", "Vulkan");
  app.commandLine.appendSwitch("use-angle", "swiftshader");
  app.commandLine.appendSwitch("use-vulkan", "swiftshader");
}
app.commandLine.appendSwitch("enable-unsafe-swiftshader");
app.commandLine.appendSwitch("autoplay-policy", "no-user-gesture-required");
// (Headless Ozone, for a Linux box with no display server, is a command-line flag: fixtures.ts passes it.)

/**
 * The ffmpeg library this process has loaded: on Linux from the process's own mappings, on macOS
 * from the shared objects Node's diagnostic report lists (the images dyld loaded, 6F Task 24).
 */
function loadedFfmpeg() {
  let path;
  if (process.platform === "linux") {
    const maps = readFileSync("/proc/self/maps", "utf8");
    path = /\s(\/\S*libffmpeg\.so)\s*$/m.exec(maps)?.[1];
  } else if (process.platform === "darwin") {
    path = (process.report.getReport().sharedObjects ?? []).find((p) => p.endsWith("/libffmpeg.dylib"));
  } else {
    return { path: undefined, sha256: undefined, note: "read on Linux and macOS only" };
  }
  if (path === undefined) return { path: undefined, sha256: undefined, note: "no libffmpeg loaded" };
  return { path, sha256: createHash("sha256").update(readFileSync(path)).digest("hex") };
}

globalThis.__finHarness = { loadedFfmpeg, versions: { electron: process.versions.electron, chrome: process.versions.chrome } };

app.on("window-all-closed", () => app.quit());
// No top-level await: Playwright's launch waits for the main module to finish evaluating.
void app.whenReady().then(async () => {
  const win = new BrowserWindow({ show: false, width: 1280, height: 720, webPreferences: { contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  await win.loadURL(url);
});
