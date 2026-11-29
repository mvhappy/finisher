// The Electron shell of the harness (6F Decision 29: harness-only, never shipped). One hidden
// window, left on `about:blank`: the runner (fixtures.ts) navigates it to the harness page once
// Playwright is attached, and reads `globalThis.__finHarness` through `ElectronApplication.evaluate`.
//
// Not loaded here (6F Task 24, #810): Playwright's `_electron.launch` with an `executablePath`
// injects no loader to hold `ready`, so a window that navigated before Playwright attached over
// CDP left it waiting for an initial navigation it had missed; the launch hung until its timeout
// (every visible open-codecs launch of the glass run, now and then a plain one).
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { app, BrowserWindow } from "electron";
import { loadedFfmpegPath, windowsModulePaths } from "../../../scripts/fetch-electron-ffmpeg.mjs";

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
 * The ffmpeg library this process has loaded (`loadedFfmpegPath`): on Linux from the process's own
 * mappings, on macOS (6F Task 24) from the shared objects of Node's report, on Windows (Task 25) from
 * the modules of every process of this executable.
 */
function loadedFfmpeg() {
  const platform = process.platform;
  if (platform !== "linux" && platform !== "darwin" && platform !== "win32") return { path: undefined, sha256: undefined, note: "read on Linux, macOS and Windows only" };
  const path = loadedFfmpegPath({
    platform,
    maps: platform === "linux" ? readFileSync("/proc/self/maps", "utf8") : "",
    // Windows: the main process never loads ffmpeg.dll; the shell's other processes (renderer, GPU) do.
    sharedObjects: platform === "linux" ? [] : [...(process.report.getReport().sharedObjects ?? []), ...(platform === "win32" ? windowsModulePaths(process.execPath) : [])],
  });
  if (path === undefined) return { path: undefined, sha256: undefined, note: "no libffmpeg loaded" };
  return { path, sha256: createHash("sha256").update(readFileSync(path)).digest("hex") };
}

globalThis.__finHarness = { loadedFfmpeg, versions: { electron: process.versions.electron, chrome: process.versions.chrome } };

app.on("window-all-closed", () => app.quit());
// No top-level await: Playwright's launch waits for the main module to finish evaluating.
void app.whenReady().then(async () => {
  // Windows: a window never shown gets about one frame a second once its page draws a canvas (2D or
  // WebGPU; `backgroundThrottling: false` and Chromium's occlusion and backgrounding switches do not
  // change it), which starved every playback row there (6F Task 25). It is shown without taking focus
  // or a taskbar button instead; elsewhere it stays hidden.
  // `FIN_HARNESS_SHOW=1` (the glass capture, `specs/glass.spec.ts`) shows it on every platform, in
  // front and focusable: the capture needs it uncovered at the display's own refresh.
  const glass = process.env.FIN_HARNESS_SHOW === "1";
  const shown = process.platform === "win32" && !glass;
  const win = new BrowserWindow({ show: false, width: 1280, height: 720, ...(shown ? { skipTaskbar: true, focusable: false } : {}), webPreferences: { contextIsolation: true, sandbox: true, backgroundThrottling: false } });
  if (shown) win.showInactive();
  if (glass) {
    win.show();
    // macOS: an app launched from a terminal does not come forward on its own.
    if (process.platform === "darwin") app.focus({ steal: true });
    win.focus();
  }
  // The fixture navigates the window once Playwright has attached; an interrupted blank load is fine.
  await win.loadURL("about:blank").catch(() => undefined);
});
