// The plugin runtime's budgets (spec 8 §15.4; 8B plan Task 19 row 2, decided 2026-11-22):
// opt-in, `FIN_PLUGIN_BUDGETS=1`. Appends one JSON line per series to `archive/sp8/budgets.jsonl`; with
// `FIN_STRICT_TIMING=1` also asserts §15.4 (a quiet reference machine), otherwise only a sanity
// bound, so a loaded host never fails it.
// - Cold start: `plugin.command.run` of a dry run on a fresh rig (a new process: spawn, `hello`,
//   the command), which bounds §15.4's "to `initialize` answered" from above; the native
//   example (`examples/plugins/rust-tools`, release build) and the TypeScript one.
// - Warm round trip: 200 commands on one warm process, as a dry run (the 5C hand-off and the
//   plugin's work) and for real (the same command with nothing left to change: through
//   `tx.commit`'s checks, no write), p50, p95 and p99.
// The plugin row of `READY` is whatever the run's `FIN_TEST_SANDBOX_READY` says; each line names it.
import { execFileSync } from "node:child_process";
import { appendFileSync, chmodSync, copyFileSync, cpSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { sandboxStatus } from "@finisher/fin-node";
import { afterEach, beforeAll, describe, expect, test } from "vitest";
import { hostPlatform } from "../src/plugins/host/program.ts";
import { tx } from "./support/ndjson-client.ts";
import { type CommandRig, commandRig, value } from "./support/plugin-command-rig.ts";

const ON = process.env.FIN_PLUGIN_BUDGETS === "1";
const STRICT = process.env.FIN_STRICT_TIMING === "1";
const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..");
const EXAMPLES = join(ROOT, "examples", "plugins");
const COLD_RUNS = 10;
const WARM_RUNS = 200;

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

let rustBinary = "";
beforeAll(async () => {
  if (!ON) return;
  // One build directory per worktree, outside the checkout (AGENTS.md): the run names it.
  const target = process.env.CARGO_TARGET_DIR;
  if (target === undefined) throw new Error("FIN_PLUGIN_BUDGETS=1 needs CARGO_TARGET_DIR (the worktree's own build directory)");
  execFileSync("cargo", ["build", "-q", "--release", "-p", "example-rust-tools", "--bin", "rust-tools"], { cwd: ROOT, stdio: "inherit" });
  rustBinary = join(target, "release", process.platform === "win32" ? "rust-tools.exe" : "rust-tools");
  const { build } = (await import(join(EXAMPLES, "ts-tools", "build.mjs"))) as { build(): string };
  build();
}, 900_000);

/** A project with one clip inside a `silence` marker, so `trim-silence` has work once. */
const SETUP = [
  (rev: number) => tx("t-assets", rev, [{ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: "media/a.mov" }, duration: "600", video: { width: 1920, height: 1080, rate: "30" }, audio: { sampleRate: 48000, channels: 2 }, fingerprint: `fp2:${"0".repeat(64)}` }]),
  (rev: number, ids: Readonly<Record<string, string>>) =>
    tx("t-clips", rev, [
      { op: "clip.insert", id: "$v0", track: "t1", at: "0", asset: ids["$a"], sourceIn: "0", duration: "1" },
      { op: "clip.insert", id: "$v1", track: "t1", at: "1", asset: ids["$a"], sourceIn: "0", duration: "1" },
      { op: "marker.add", id: "$m", timeline: "tl1", at: "1", duration: "1", label: "silence" },
    ]),
];

type Example = "rust-tools" | "ts-tools";

async function rig(name: Example): Promise<CommandRig> {
  const src = join(EXAMPLES, name);
  const manifest = JSON.parse(readFileSync(join(src, "finisher-plugin.json"), "utf8")) as { id: string; version: string; permissions: object[]; runtime: { exec?: Record<string, string> } };
  return commandRig({
    id: manifest.id,
    version: manifest.version,
    grants: manifest.permissions,
    cleanups,
    setup: SETUP,
    place: (dir) => {
      if (name === "rust-tools") {
        const platform = hostPlatform();
        const rel = manifest.runtime.exec![platform]!;
        writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ ...manifest, platforms: [platform], runtime: { type: "native", exec: { [platform]: rel } } }));
        cpSync(join(src, "i18n"), join(dir, "i18n"), { recursive: true });
        const exec = join(dir, ...rel.split("/"));
        mkdirSync(dirname(exec), { recursive: true });
        copyFileSync(rustBinary, exec);
        chmodSync(exec, 0o755);
      } else {
        cpSync(join(src, "finisher-plugin.json"), join(dir, "finisher-plugin.json"));
        cpSync(join(src, "messages"), join(dir, "messages"), { recursive: true });
        cpSync(join(src, "dist"), join(dir, "dist"), { recursive: true });
      }
    },
  });
}

// Read only when the run is opted in (a skipped suite's body is still collected).
const runnable = (name: Example) => ON && (JSON.parse(readFileSync(join(EXAMPLES, name, "finisher-plugin.json"), "utf8")) as { platforms: string[] }).platforms.includes(hostPlatform());

/** Milliseconds of one `plugin.command.run`, checked to have answered as `want`. */
async function timed(r: CommandRig, more: Record<string, unknown>, want?: string): Promise<number> {
  const t0 = performance.now();
  const v = value(await r.run("trim-silence", {}, more));
  const ms = performance.now() - t0;
  if (want !== undefined) expect(v.outcome).toBe(want);
  return ms;
}

const pct = (xs: number[], p: number) => {
  const s = [...xs].sort((a, b) => a - b);
  return Math.round(s[Math.min(s.length - 1, Math.ceil((p / 100) * s.length) - 1)]! * 100) / 100;
};

function report(series: string, name: Example, xs: number[]): { p50: number; p95: number; p99: number } {
  const r = { p50: pct(xs, 50), p95: pct(xs, 95), p99: pct(xs, 99) };
  const plugin = sandboxStatus().plugin.kind;
  const line = JSON.stringify({ series, example: name, runs: xs.length, ...r, max: pct(xs, 100), os: process.platform, node: process.version, pluginProfile: plugin });
  // The numbers go to `archive/sp8/` (git-ignored, AGENTS.md), one JSON line per series.
  mkdirSync(join(ROOT, "archive", "sp8"), { recursive: true });
  appendFileSync(join(ROOT, "archive", "sp8", "budgets.jsonl"), `${line}\n`);
  return r;
}

describe.skipIf(!ON)("plugin budgets (spec 8 §15.4)", () => {
  for (const name of ["rust-tools", "ts-tools"] as const) {
    test.skipIf(!runnable(name))(`${name}: cold start and the warm round trip`, async () => {
      const cold: number[] = [];
      for (let i = 0; i < COLD_RUNS; i++) {
        const r = await rig(name);
        cold.push(await timed(r, { dryRun: true }, "data"));
        for (const c of cleanups.splice(0).reverse()) await c();
      }
      const c = report("cold", name, cold);
      const r = await rig(name);
      await timed(r, {}); // warms the process and leaves nothing to trim (each example trims its own way)
      const dry: number[] = [];
      const real: number[] = [];
      for (let i = 0; i < WARM_RUNS; i++) dry.push(await timed(r, { dryRun: true }, "data"));
      for (let i = 0; i < WARM_RUNS; i++) real.push(await timed(r, {}, "data"));
      const d = report("warm-dry", name, dry);
      const w = report("warm-commit-path", name, real);
      if (STRICT) {
        // §15.4's cold budget is before the sandbox launch: judged where the profile is off.
        if (sandboxStatus().plugin.kind !== "enforced") expect(c.p50).toBeLessThanOrEqual(name === "rust-tools" ? 150 : 400);
        expect(d.p95).toBeLessThanOrEqual(20);
        expect(w.p95).toBeLessThanOrEqual(20);
      } else {
        expect(c.p50).toBeLessThan(10_000);
        expect(d.p95).toBeLessThan(2_000);
      }
    }, 900_000);
  }
});
