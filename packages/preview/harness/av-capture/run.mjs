// The glass run's one command (6F Task 24, #810; README.md here): `pnpm --filter @finisher/preview
// glass [-- --shell chromium|electron|electron-open-codecs] [--runs N] [--video display|window]
// [--audio display|window] [--prepare]`. Builds the capture tool, checks Screen Recording access, the session and the
// display before anything slow, builds what the harness needs when it is missing or older than
// the Rust sources (fin-node and the wasm, by mtime; the preview always; `--prepare` does only
// this, ahead of the run), then runs `specs/glass.spec.ts` in one shell with FIN_GLASS=1 and FIN_STRICT_TIMING=1. macOS only.
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { chromium } from "@playwright/test";
import { checkoutTarget } from "../../../../scripts/fetch-electron-ffmpeg.mjs";
import { buildTool, check, newestSourceMs, staleBuild } from "../glass-run.ts";

const here = dirname(fileURLToPath(import.meta.url));
const pkg = resolve(here, "../..");
const repo = resolve(pkg, "../..");

// pnpm hands a script its own `--` too.
const { values } = parseArgs({
  args: process.argv.slice(2).filter((a) => a !== "--"),
  options: {
    shell: { type: "string", default: "chromium" },
    runs: { type: "string", default: "20" },
    audio: { type: "string", default: "display" },
    video: { type: "string", default: "display" },
    prepare: { type: "boolean", default: false },
  },
});
if (process.platform !== "darwin") {
  console.error("the glass capture is the macOS procedure (README.md); Windows and Linux have their own");
  process.exit(2);
}
if (!["chromium", "electron", "electron-open-codecs"].includes(values.shell)) throw new Error(`--shell ${values.shell}: chromium, electron or electron-open-codecs`);
if (!/^[1-9]\d*$/.test(values.runs)) throw new Error(`--runs ${values.runs}: a positive count`);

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

const tool = buildTool(join(checkoutTarget(), "glass"));
// The run needs Playwright's full (headed) Chromium, not only the headless shell the other rows use.
if (values.shell === "chromium" && !existsSync(chromium.executablePath())) {
  console.error(`glass: Playwright's Chromium is missing (${chromium.executablePath()}): run \`pnpm --filter @finisher/preview exec playwright install chromium\``);
  process.exit(2);
}
if (!values.prepare) {
  const c = check(tool);
  if (!c.ok) {
    console.error(`glass: cannot capture: ${c.problem}`);
    process.exit(2);
  }
}
// A build older than any Rust source is rebuilt, not only a missing one: after a merge an old
// fin-node answered the new server's calls with missing functions.
const mtime = (p) => (existsSync(p) ? statSync(p).mtimeMs : undefined);
const sources = newestSourceMs([join(repo, "crates"), join(repo, "Cargo.toml"), join(repo, "Cargo.lock")]);
const finNode = join(repo, "packages/fin-node");
const addon = readdirSync(finNode).find((n) => n.endsWith(".node"));
const finNodeBuilt = [addon === undefined ? undefined : mtime(join(finNode, addon)), mtime(join(finNode, "fin-workers"))];
if (finNodeBuilt.some((t) => staleBuild(t, [sources]))) step("building fin-node (cargo, release)", "pnpm", ["--filter", "@finisher/fin-node", "build"]);
if (staleBuild(mtime(join(pkg, "dist/wasm/fin_wasm_bg.wasm")), [sources])) step("building the wasm and the preview", "pnpm", ["--filter", "@finisher/preview", "build"]);
else step("building the preview", "node", ["scripts/build-preview.mjs"]);
if (values.prepare) {
  console.log(`glass: prepared; the run is: pnpm --filter @finisher/preview glass -- --shell ${values.shell} --runs ${values.runs}`);
  process.exit(0);
}
const env = { ...process.env, FIN_GLASS: "1", FIN_STRICT_TIMING: "1", FIN_GLASS_TOOL: tool, FIN_GLASS_RUNS: values.runs, FIN_GLASS_AUDIO: values.audio, FIN_GLASS_VIDEO: values.video };
step(`capturing ${values.runs} runs in ${values.shell} (keep the Mac unlocked, the display awake and the window uncovered)`, "pnpm", ["exec", "playwright", "test", "-c", "harness/playwright.config.ts", "glass", "--project", values.shell], { cwd: pkg, env });
