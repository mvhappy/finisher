// 6F Task 21 (Decision 11, spec §10.2, Decision 25's sampling row): one sampling rule. The preview
// draws each clip with the source frame `frame_at` names on the original's sample table: frame `i`
// owns `(m(i−1), m(i)]`, `m(i)` the midpoint of its pts and the next, a tie going to the earlier
// frame. Two projects on the run's server, each clip's proxy made by the server:
// - the e2e reel (`reel.ts`): a 30 fps CFR shot in three clips, two at speed 3/2 with in-points;
// - the VFR fixture rotated 90° (`make_fixture --vfr --rotate 90`, as `scripts/e2e/look.mjs`: frame
//   durations 1, 1, 2, 1, 3 thirtieths), one clip from 0.
// Each probe is a timeline time whose source time is a midpoint `m(k)` exactly, or a
// ten-millionth of a second of timeline either side; the native evaluation (`fin eval frame`)
// must put the source there, the preview's plan (`fin-wasm`) must say the same, and the frame id
// the preview drew the clip with (read at the planes ingest, `sampling-rows.ts`) must be `k` at
// the midpoint and just before it, `k + 1` just after. A clip's timeline-to-source map is read off
// the native plan at two times inside it, never assumed; probes keep 0.6 s clear of the clip's
// ends (the reel's dissolve).
import { execFileSync } from "node:child_process";
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import type {} from "../harness.ts";
import type { ProbeSeen } from "../sampling-rows.ts";
import { parity, serveParity } from "../corpus.ts";
import { expect, type RunningHarness, test } from "../fixtures.ts";
import { e2e, reel } from "../reel.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

/** An exact rational as two bigints. */
type Q = readonly [bigint, bigint];
const gcd = (a: bigint, b: bigint): bigint => (b === 0n ? (a < 0n ? -a : a) : gcd(b, a % b));
const q = (n: bigint, d: bigint = 1n): Q => {
  if (d < 0n) [n, d] = [-n, -d];
  const g = gcd(n, d) || 1n;
  return [n / g, d / g];
};
const parse = (s: string): Q => {
  const [n, d = "1"] = s.split("/");
  if (n!.includes(".")) {
    const [w, f] = n!.split(".");
    return q(BigInt(w! + f!) , 10n ** BigInt(f!.length) * BigInt(d));
  }
  return q(BigInt(n!), BigInt(d));
};
const add = (a: Q, b: Q): Q => q(a[0] * b[1] + b[0] * a[1], a[1] * b[1]);
const sub = (a: Q, b: Q): Q => add(a, [-b[0], b[1]]);
const mul = (a: Q, b: Q): Q => q(a[0] * b[0], a[1] * b[1]);
const div = (a: Q, b: Q): Q => q(a[0] * b[1], a[1] * b[0]);
const show = (a: Q): string => (a[1] === 1n ? `${a[0]}` : `${a[0]}/${a[1]}`);
const lt = (a: Q, b: Q): boolean => a[0] * b[1] < b[0] * a[1];

/** A timeline-to-source map, `s = a + b·t`, over `[from, to]`. */
interface ClipMap {
  readonly item: string;
  readonly a: Q;
  readonly b: Q;
  readonly from: Q;
  readonly to: Q;
}

interface PlanLayer {
  item: string;
  kind: string;
  source?: { asset: string; time: string };
  children?: PlanLayer[];
}
const clipLayers = (ls: readonly PlanLayer[], out: PlanLayer[] = []): PlanLayer[] => {
  for (const l of ls) {
    if (l.kind === "clip" && l.source !== undefined) out.push(l);
    if (l.children !== undefined) clipLayers(l.children, out);
  }
  return out;
};

/** The native plan's clip layers at `t`: item → source time. */
function nativeAt(h: RunningHarness, dir: string, t: string): Map<string, string> {
  const r = h.fin(["eval", "frame", "--at", t], { cwd: dir }) as { plan: { layers: PlanLayer[] } };
  return new Map(clipLayers(r.plan.layers).map((l) => [l.item, l.source!.time]));
}

/** Each clip's map, read off the native plan on a grid of `step` from `step / 2` to `end`. */
function clipMaps(h: RunningHarness, dir: string, end: Q, step: Q): ClipMap[] {
  const seen = new Map<string, Array<{ t: Q; s: Q }>>();
  for (let t = div(step, q(2n)); lt(t, end); t = add(t, step)) {
    const at = nativeAt(h, dir, show(t));
    // Only where one clip shows: a transition's window has two.
    if (at.size !== 1) continue;
    for (const [item, s] of at) (seen.get(item) ?? seen.set(item, []).get(item)!).push({ t, s: parse(s) });
  }
  return [...seen].map(([item, xs]) => {
    const [p, r] = [xs[0]!, xs[xs.length - 1]!];
    const b = div(sub(r.s, p.s), sub(r.t, p.t));
    return { item, b, a: sub(p.s, mul(b, p.t)), from: p.t, to: r.t };
  });
}

interface Probe {
  readonly time: string;
  readonly label: string;
  readonly item: string;
  readonly source: string;
  readonly frame: number;
}

/** A ten-millionth of a second of timeline. */
const EPS: Q = [1n, 10_000_000n];

/**
 * For each clip, `per` midpoints `m(k)` of `pts` (in `1/30` s) spread over the clip, kept `margin`
 * clear of its ends: each at the midpoint and just before (frame `k`), and just after (`k + 1`).
 */
function probes(maps: readonly ClipMap[], pts: readonly number[], per: number, margin: Q): Probe[] {
  const out: Probe[] = [];
  for (const m of maps) {
    const ks: number[] = [];
    for (let k = 0; k + 1 < pts.length; k++) {
      const mid = q(BigInt(pts[k]! + pts[k + 1]!), 60n);
      const t = div(sub(mid, m.a), m.b);
      if (lt(add(m.from, margin), t) && lt(t, sub(m.to, margin))) ks.push(k);
    }
    const picked = Array.from({ length: Math.min(per, ks.length) }, (_, i) => ks[Math.floor((i * (ks.length - 1)) / Math.max(1, per - 1))]!);
    for (const k of new Set(picked)) {
      const mid = q(BigInt(pts[k]! + pts[k + 1]!), 60n);
      const t = div(sub(mid, m.a), m.b);
      for (const [label, at, frame] of [["mid", t, k], ["before", sub(t, EPS), k], ["after", add(t, EPS), k + 1]] as const) {
        out.push({ time: show(at), label: `${m.item} ${label} m(${k})`, item: m.item, source: show(add(m.a, mul(m.b, at))), frame });
      }
    }
  }
  return out;
}

/** The VFR fixture's pts in 1/30 s: durations cycle 1, 1, 2, 1, 3 (`fin_codecs::fixture`). */
const vfrPts = (n: number): number[] => {
  const cycle = [1, 1, 2, 1, 3];
  const out: number[] = [];
  for (let i = 0, t = 0; i < n; t += cycle[i % 5]!, i++) out.push(t);
  return out;
};

const VFR_FRAMES = 60;
interface Built {
  projectId: string;
  timeline: string;
  dir: string;
}
const vfrs = new Map<string, Promise<Built>>();
/** The VFR fixture rotated 90° on a timeline of its own, its proxy made; once per server. */
function vfr(h: RunningHarness): Promise<Built> {
  let r = vfrs.get(h.origin);
  if (r === undefined) vfrs.set(h.origin, (r = buildVfr(h)));
  return r;
}
async function buildVfr(h: RunningHarness): Promise<Built> {
  const { tagged, tagOf } = await e2e();
  const dir = join(h.projectRoot, "vfr");
  h.fin(["project", "create", dir, "--name", "VFR"], { cwd: h.projectRoot });
  const f = (args: string[]) => h.fin(args, { cwd: dir }) as Record<string, any>;
  const id = tagged(tagOf(f(["track", "add", "--kind", "video"]).bindings.$track as string));
  const args = ["run", "-q", "--locked", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", join(dir, "b.mp4"), "--size", "960x540", "--rate", "30", "--frames", String(VFR_FRAMES), "--vfr", "--rotate", "90", "--seed", "2"];
  execFileSync("cargo", args, { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 900_000 });
  f(["asset", "add", "b.mp4"]);
  f(["clip", "insert", "--track", "t1", "--asset", id("a1"), "--at", "0", "--dur", "3s"]);
  f(["media", "proxy", id("a1")]);
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const projectId = projects.find((p) => p.dir === dir)?.projectId;
  if (projectId === undefined) throw new Error(`project.list has no project at ${dir}`);
  const snap = await h.call<{ project: { timelines: Array<{ id: string }> } }>("snapshot.get", { projectId, branch: "main" });
  return { projectId, timeline: snap.project.timelines[0]!.id, dir };
}

/**
 * What the shell lacks of what the row needs: `required` when the host must have it
 * (`FIN_REQUIRE_BROWSER_GPU=1` for WebGPU, `FIN_REQUIRE_HW_DECODE=1` for the decode), else `skipped`.
 */
function missingApis(has: { gpu: boolean; av1: boolean }, env: Record<string, string | undefined>): { required: string[]; skipped: string[] } {
  const out = { required: [] as string[], skipped: [] as string[] };
  if (!has.gpu) (env.FIN_REQUIRE_BROWSER_GPU === "1" ? out.required : out.skipped).push("no WebGPU");
  if (!has.av1) (env.FIN_REQUIRE_HW_DECODE === "1" || env.FIN_REQUIRE_BROWSER_GPU === "1" ? out.required : out.skipped).push("no AV1 decode (VideoDecoder.isConfigSupported)");
  return out;
}

const ready = new WeakSet<object>();
async function run(page: import("@playwright/test").Page, h: RunningHarness, b: Built, ps: readonly Probe[]): Promise<ProbeSeen[]> {
  if (!ready.has(page)) {
    await serveParity(page);
    page.on("console", (m) => {
      if (m.text().startsWith("sampling:")) console.log(m.text());
    });
    await page.exposeFunction("__finTicket", () => h.ticket());
    ready.add(page);
  }
  return page.evaluate((o) => window.__harness.sampling.frameIds(o), { ws: `${h.origin.replace(/^http/, "ws")}/rpc`, projectId: b.projectId, timeline: b.timeline, times: ps.map((p) => p.time), width: 320, height: 568 });
}

/** Every probe: the native plan's source, the preview's plan's, and the frame drawn. */
function check(h: RunningHarness, dir: string, ps: readonly Probe[], seen: readonly ProbeSeen[], info: import("@playwright/test").TestInfo): void {
  expect(seen).toHaveLength(ps.length);
  const off: string[] = [];
  ps.forEach((p, i) => {
    const s = seen[i]!;
    const native = nativeAt(h, dir, p.time).get(p.item);
    const layer = s.layers.find((l) => l.item === p.item);
    const row = { probe: p.label, time: p.time, want: { source: p.source, frame: p.frame }, native, preview: layer ?? null, stale: s.stale, tries: s.tries, skipped: s.skipped };
    info.annotations.push({ type: "probe", description: JSON.stringify(row) });
    // The native evaluation puts the source exactly there (the probe's arithmetic holds) ...
    if (native === undefined || show(parse(native)) !== p.source) off.push(`${p.label}: native source ${native}, want ${p.source}`);
    // ... the preview's evaluation says the same ...
    else if (layer === undefined || layer.sourceTime === null || show(parse(layer.sourceTime)) !== p.source) off.push(`${p.label}: preview source ${layer?.sourceTime}, native ${native}`);
    // ... and the preview drew the frame `frame_at` names there.
    else if (s.stale || layer.id !== p.frame) off.push(`${p.label}: drew frame ${layer.id}${s.stale ? " (stale)" : ""}, want ${p.frame}`);
  });
  expect(off).toEqual([]);
}

// The skip rule alone (no browser): a missing API skips, unless the host is told it must have it.
test("sampling_skip_fails_where_required", () => {
  const none = { gpu: false, av1: false };
  expect(missingApis(none, {})).toEqual({ required: [], skipped: ["no WebGPU", "no AV1 decode (VideoDecoder.isConfigSupported)"] });
  expect(missingApis(none, { FIN_REQUIRE_BROWSER_GPU: "1" }).skipped).toEqual([]);
  expect(missingApis({ gpu: true, av1: false }, { FIN_REQUIRE_HW_DECODE: "1" })).toEqual({ required: ["no AV1 decode (VideoDecoder.isConfigSupported)"], skipped: [] });
  expect(missingApis({ gpu: false, av1: true }, { FIN_REQUIRE_HW_DECODE: "1" })).toEqual({ required: [], skipped: ["no WebGPU"] });
  // FIN_REQUIRE_BROWSER_GPU=1 also requires the decode: only AV1 missing still fails.
  expect(missingApis({ gpu: true, av1: false }, { FIN_REQUIRE_BROWSER_GPU: "1" }).required).toEqual(["no AV1 decode (VideoDecoder.isConfigSupported)"]);
  expect(missingApis({ gpu: true, av1: true }, { FIN_REQUIRE_BROWSER_GPU: "1" })).toEqual({ required: [], skipped: [] });
});

test.describe("sampling", () => {
  test.beforeAll(() => {
    test.setTimeout(1_800_000);
    parity();
  });

  test("sampling_rule_frame_ids", async ({ opened, harness, shell }, info) => {
    test.setTimeout(1_200_000);
    const has = await opened.page.evaluate(async () => ({ gpu: "gpu" in navigator, av1: typeof VideoDecoder !== "undefined" && (await VideoDecoder.isConfigSupported({ codec: "av01.0.04M.08", codedWidth: 320, codedHeight: 180 })).supported === true }));
    // A missing API skips with a notice, or fails where the host must have it (Global Constraints).
    const missing = missingApis(has, process.env);
    if (missing.required.length > 0) throw new Error(`${shell}: ${missing.required.join(", ")} (required here)`);
    test.skip(missing.skipped.length > 0, `${shell}: ${missing.skipped.join(", ")}`);
    // The reel: the shot is 30 fps CFR, so m(k) = (2k + 1)/60 s.
    const r = await reel(harness);
    const reelMaps = clipMaps(harness, r.dir, q(30n), q(1n, 2n));
    expect(reelMaps.length, JSON.stringify(reelMaps.map((m) => m.item))).toBeGreaterThanOrEqual(3);
    expect(reelMaps.some((m) => show(m.b) === "3/2"), "a clip at speed 3/2").toBe(true);
    const cfr = Array.from({ length: 450 }, (_, i) => i);
    const reelProbes = probes(reelMaps, cfr, Number(process.env.FIN_SAMPLING_PER ?? 4), q(3n, 5n));
    // The VFR fixture, rotated: the uneven midpoints.
    const v = await vfr(harness);
    const vfrMaps = clipMaps(harness, v.dir, q(3n), q(1n, 4n));
    expect(vfrMaps).toHaveLength(1);
    const vfrProbes = probes(vfrMaps, vfrPts(VFR_FRAMES), 6, q(1n, 10n));
    info.annotations.push({ type: "probes", description: `reel ${reelProbes.length} (${reelMaps.map((m) => `${m.item} s = ${show(m.a)} + ${show(m.b)}·t`).join("; ")}), vfr ${vfrProbes.length}` });
    check(harness, r.dir, reelProbes, await run(opened.page, harness, r, reelProbes), info);
    check(harness, v.dir, vfrProbes, await run(opened.page, harness, v, vfrProbes), info);
  });
});
