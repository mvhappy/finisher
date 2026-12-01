// The glass run's one command (6F Task 24, #810; README.md here):
//   pnpm --filter @finisher/preview glass [-- --shell chromium|electron|electron-open-codecs]
//     [--runs N] [--fps 30|60] [--video display|window] [--audio display|window] [--prepare]
//     [--resumes N] [--suspend] [--pause-ms MS] [--warmup N] [--power-check]
// Builds the capture tool and checks Screen Recording access, the session and the display before
// anything slow; rebuilds fin-node and the wasm unless their stamps name this tree, and the
// preview always (`--prepare` does only this, ahead of the run); then runs `specs/glass.spec.ts`
// in one shell with FIN_GLASS=1 and FIN_STRICT_TIMING=1. macOS only. `--power-check` runs
// `specs/power.spec.ts` instead (FIN_POWER=1): no capture tool, Chromium only.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { chromium } from "@playwright/test";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import { outDir as wasmOut } from "../../../../scripts/build-wasm.mjs";
import { buildTool, check, staleBuild, treeKey } from "../glass-run.ts";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(here, "../..");
const repo = resolve(pkg, "../..");

// pnpm hands a script its own `--` too.
const { values } = parseArgs({
  args: process.argv.slice(2).filter((a) => a !== "--"),
  options: {
    shell: { type: "string", default: "chromium" },
    runs: { type: "string", default: "20" },
    fps: { type: "string", default: "30" },
    audio: { type: "string", default: "display" },
    video: { type: "string", default: "display" },
    prepare: { type: "boolean", default: false },
    resumes: { type: "string", default: "0" },
    suspend: { type: "boolean", default: false },
    "pause-ms": { type: "string", default: "1000" },
    warmup: { type: "string", default: "0" },
    "power-check": { type: "boolean", default: false },
  },
});
if (process.platform !== "darwin") {
  console.error("the glass capture is the macOS procedure (README.md); Windows and Linux have their own");
  process.exit(2);
}
if (!["chromium", "electron", "electron-open-codecs"].includes(values.shell)) throw new Error(`--shell ${values.shell}: chromium, electron or electron-open-codecs`);
if (!/^[1-9]\d*$/.test(values.runs)) throw new Error(`--runs ${values.runs}: a positive count`);
if (!/^\d+$/.test(values["pause-ms"])) throw new Error(`--pause-ms ${values["pause-ms"]}: milliseconds between runs`);
if (!/^\d+$/.test(values.warmup)) throw new Error(`--warmup ${values.warmup}: a count`);
const power = values["power-check"];
if (power && values.shell !== "chromium") throw new Error("--power-check runs in Chromium only (it hides the page by emulating it in the page; the other shells are not set up for it)");
if (!/^\d+$/.test(values.resumes)) throw new Error(`--resumes ${values.resumes}: a count`);
if (!["30", "60"].includes(values.fps)) throw new Error(`--fps ${values.fps}: 30 or 60 (the timeline's frame rate)`);

const step = (what, cmd, args, opts = {}) => {
  const t0 = Date.now();
  console.log(`glass: ${what}`);
  const r = spawnSync(cmd, args, { stdio: "inherit", cwd: repo, ...opts });
  if (r.status !== 0) {
    console.error(`glass: ${what} failed (${cmd} ${args.join(" ")}: exit ${r.status ?? r.signal})`);
    process.exit(1);
  }
  console.log(`glass: ${what} took ${Math.round((Date.now() - t0) / 1000)} s`);
};

const tool = power ? undefined : buildTool(join(checkoutTarget(), "glass"));
// The run needs Playwright's full (headed) Chromium, not only the headless shell the other rows use.
if (values.shell === "chromium" && !existsSync(chromium.executablePath())) {
  console.error(`glass: Playwright's Chromium is missing (${chromium.executablePath()}): run \`pnpm --filter @finisher/preview exec playwright install chromium\``);
  process.exit(2);
}
if (!values.prepare && tool !== undefined) {
  const c = check(tool);
  if (!c.ok) {
    console.error(`glass: cannot capture: ${c.problem}`);
    process.exit(2);
  }
}
// fin-node and the wasm are rebuilt unless a stamp beside them names this tree (`treeKey`: the
// commit, the uncommitted changes, the untracked files). An old fin-node after a merge answered
// the new server with missing functions; a check of a few source folders' mtimes misses the
// builds' inputs elsewhere (JSON limits, shaders, submodules), so the whole tree is the key.
const key = treeKey(repo);
const stamps = join(checkoutTarget(), "glass", "stamps");
mkdirSync(stamps, { recursive: true });
const stampOf = (name) => (existsSync(join(stamps, name)) ? readFileSync(join(stamps, name), "utf8") : undefined);
const finNode = join(repo, "packages/fin-node");
const finNodeFiles = [`fin-node.${process.platform}-${process.arch}.node`, "fin-workers", "fin-sandbox-exec"].map((f) => join(finNode, f));
if (staleBuild({ present: finNodeFiles.every((f) => existsSync(f)), stamp: stampOf("fin-node"), key })) {
  step("building fin-node (cargo, release)", "pnpm", ["--filter", "@finisher/fin-node", "build"]);
  writeFileSync(join(stamps, "fin-node"), key);
}
if (staleBuild({ present: existsSync(join(wasmOut(), "fin_wasm_bg.wasm")), stamp: stampOf("wasm"), key })) {
  step("building the wasm and the preview", "pnpm", ["--filter", "@finisher/preview", "build"]);
  writeFileSync(join(stamps, "wasm"), key);
} else step("building the preview", "node", ["scripts/build-preview.mjs"]);
if (values.prepare) {
  console.log(`glass: prepared; the run is: pnpm --filter @finisher/preview glass -- --shell ${values.shell} --runs ${values.runs} --fps ${values.fps}`);
  process.exit(0);
}
if (power) {
  step("the power check (about 3 minutes; keep the Mac awake and quiet, no other app playing sound)", "pnpm", ["exec", "playwright", "test", "-c", "harness/playwright.config.ts", "harness/specs/power.spec.ts", "--project", "chromium"], { cwd: pkg, env: { ...process.env, FIN_POWER: "1" } });
  process.exit(0);
}
const env = { ...process.env, FIN_GLASS: "1", FIN_STRICT_TIMING: "1", FIN_GLASS_TOOL: tool, FIN_GLASS_RUNS: values.runs, FIN_GLASS_FPS: values.fps, FIN_GLASS_AUDIO: values.audio, FIN_GLASS_VIDEO: values.video, FIN_GLASS_RESUMES: values.resumes, FIN_GLASS_SUSPEND: values.suspend ? "1" : "0", FIN_GLASS_PAUSE_MS: values["pause-ms"], FIN_GLASS_WARMUP: values.warmup };
step(`capturing ${values.runs} runs in ${values.shell} (keep the Mac unlocked, the display awake and the window uncovered)`, "pnpm", ["exec", "playwright", "test", "-c", "harness/playwright.config.ts", "harness/specs/glass.spec.ts", "--project", values.shell], { cwd: pkg, env });
