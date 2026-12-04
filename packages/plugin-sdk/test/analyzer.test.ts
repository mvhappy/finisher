// The SDK's analyzer entry (plan 8C Task 26) against a fake host over real stdio: `hello` names
// `plugin.analyze` v1, a cold job's `media.pcm` call and the read of its `in/` file, progress,
// the artifact written to `out/` with its declared size and BLAKE3, and the error contract of
// `crates/fin-plugin-sdk/tests/fixtures/analyzer-contract.json`, which the Rust SDK's
// `tests/analyzer.rs` answers too (both SDKs, one contract). Progress reaches the host while the
// job's own call is pending (a gate the host opens only after the reports, never a sleep).
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { blake3Hex, outputNameOk, rootEnvName } from "../src/index.ts";
import { bundle } from "../tools/bundle.mjs";
import { FakeHost } from "./fake-host.ts";

interface Case {
  readonly analyzer: string;
  readonly run?: Record<string, unknown>;
  readonly calls: number;
  readonly error: { readonly code: string; readonly message?: string; readonly details: unknown };
}
const CONTRACT = JSON.parse(readFileSync(join(import.meta.dirname, "../../../crates/fin-plugin-sdk/tests/fixtures/analyzer-contract.json"), "utf8")) as {
  readonly fingerprint: string;
  readonly durationMs: number;
  readonly roundTrip: { readonly analyzer: string; readonly calls: unknown[]; readonly progress: unknown[]; readonly artifact: { kind: string; file: string; text: string; contentBlake3: string } };
  readonly errors: ReadonlyArray<Case>;
};
const FP = CONTRACT.fingerprint;

let tmp: string;
let plugin: string;
let probe: string;
const hosts: FakeHost[] = [];

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-plugin-sdk-analyzer-")));
  plugin = join(tmp, "pkg", "analyzer.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "analyzer-plugin.ts"), outfile: plugin });
  probe = join(tmp, "pkg", "probe.mjs");
  bundle({ entry: join(import.meta.dirname, "fixtures", "probe-plugin.ts"), outfile: probe });
});

afterEach(() => {
  for (const h of hosts.splice(0)) h.kill();
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

let dirs = 0;

/** A job's fresh `in/` and `out/`. */
function jobDirs(): { readonly input: string; readonly output: string } {
  const root = join(tmp, `job-${++dirs}`);
  const d = { input: join(root, "in"), output: join(root, "out") };
  mkdirSync(d.input, { recursive: true });
  mkdirSync(d.output, { recursive: true });
  return d;
}

/** `n` frames of a 440 Hz sine at 16 kHz from frame `start`, as `f32` little-endian (the Rust test's `sine`). */
function sine(start: number, n: number): Buffer {
  const b = Buffer.alloc(n * 4);
  for (let i = 0; i < n; i++) b.writeFloatLE(Math.fround(0.5 * Math.sin(((start + i) / 16000) * 440 * 2 * Math.PI)), i * 4);
  return b;
}

/** The plugin started with `d` as its `in`/`out` roots; `media.pcm` served as the contract says. */
function start(d: { readonly input: string; readonly output: string }, main = plugin, flags: ReadonlyArray<string> = []): FakeHost {
  const h = new FakeHost([...flags, main], { [rootEnvName("in")!]: d.input, [rootEnvName("out")!]: d.output, [rootEnvName("tmp")!]: d.input });
  hosts.push(h);
  let n = 0;
  h.calls["media.pcm"] = (params: { fingerprint?: string; range?: { fromMs: number; toMs: number } }) => {
    if (params.fingerprint !== FP) return { error: { code: "ARTIFACT_NOT_FOUND", message: "no such input", details: { fingerprint: params.fingerprint } } };
    const file = `pcm-${++n}.f32`;
    const r = params.range ?? { fromMs: 0, toMs: CONTRACT.durationMs };
    const from = r.fromMs * 16;
    const frames = (r.toMs - r.fromMs) * 16;
    writeFileSync(join(d.input, file), sine(from, frames));
    return { file, rate: 16000, channels: 1, frames, startSample: from };
  };
  return h;
}

/** The plugin-facing `start` of a cold `plugin.analyze` v1 job of `analyzer` (the Rust support's `analyze_start`). */
function analyzeJob(h: FakeHost, id: string, analyzer: string, patch: Record<string, unknown> = {}): void {
  const run = {
    analyzer,
    artifact: "ar:transcript:0123456789abcdef",
    recipe: {
      spec: { analyzer, analyzerVersion: "0.1.0", models: [], params: {} },
      input: { fingerprint: FP, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 3, audioVersion: 2, decoderClass: "fin-codecs" } },
      runtime: { ort: "1.31.0", provider: "cpu" },
    },
    input: { fingerprint: FP, durationMs: CONTRACT.durationMs },
    params: {},
    models: [],
    ...patch,
  };
  const extra = {
    hostApi: "1.6.0",
    plugin: { id: "@test/analyzers", version: "0.1.0" },
    grants: [{ perm: "media:read" }],
    handles: { in: { kind: "dir", access: "read" }, out: { kind: "dir", access: "readWrite" }, tmp: { kind: "dir", access: "readWrite" } },
    locale: "en",
    limits: { timeoutS: 600, messageBytes: 1 << 20, pageBytes: 768_000 },
    features: ["call:media.pcm", "kind:analyzers"],
  };
  h.start({ id, kind: "plugin.analyze", kindVersion: 1, attempt: 1, params: run, extra } as never, 5000, [
    { name: "in/", handle: "in", path: "", mode: "read" },
    { name: "out/", handle: "out", path: "", mode: "write" },
  ]);
}

/** One cold job of `analyzer`: its outcome and the host's view of it. */
async function runOne(d: { readonly input: string; readonly output: string }, analyzer: string, patch?: Record<string, unknown>) {
  const h = start(d);
  analyzeJob(h, "j1", analyzer, patch);
  const end = await h.outcome("j1");
  expect(await h.exited).toBe(0);
  expect(h.problems).toEqual([]);
  return { h, end: end as typeof end & { value?: unknown; error?: { code: string; message: string; details?: unknown } } };
}

describe("an analyzer plugin", () => {
  test("hello names plugin.analyze v1; a plugin without analyzers refuses the kind", async () => {
    const d = jobDirs();
    const h = start(d);
    expect((await h.next()) as unknown).toMatchObject({ t: "hello", kinds: [{ kind: "plugin.command", version: 1 }, { kind: "plugin.analyze", version: 1 }] });
    const p = start(d, probe);
    expect((await p.next()) as unknown).toMatchObject({ t: "hello", kinds: [{ kind: "plugin.command", version: 1 }] });
    analyzeJob(p, "j1", "echo");
    const end = (await p.outcome("j1")) as unknown as { error: { code: string; details: unknown } };
    expect([end.error.code, end.error.details]).toEqual(["PLUGIN_PROTOCOL", { reason: "kind", kind: "plugin.analyze", version: 1 }]);
    expect(p.callsOf("media.pcm")).toEqual([]);
  });

  test("sdk_analyzer_round_trip: the contract's echo job, its calls, progress and artifact", async () => {
    const d = jobDirs();
    const rt = CONTRACT.roundTrip;
    const { h, end } = await runOne(d, rt.analyzer);
    expect(end.t).toBe("result");
    const want = rt.artifact;
    const written = readFileSync(join(d.output, want.file));
    expect(written.toString("utf8")).toBe(want.text);
    expect(blake3Hex(written)).toBe(want.contentBlake3);
    expect(end.value).toEqual({ artifacts: [{ kind: want.kind, file: want.file, bytes: Buffer.byteLength(want.text), contentBlake3: want.contentBlake3 }] });
    expect(h.callsOf("media.pcm").map((c) => ({ method: c.method, params: c.params }))).toEqual(rt.calls);
    const progress = h.got.filter((m) => m.t === "progress").map((m) => ({ ...(m as object), v: undefined, seq: undefined, t: undefined }));
    expect(progress).toEqual(rt.progress.map((p) => ({ job: "j1", ...(p as object), v: undefined, seq: undefined, t: undefined })));
  });

  test("analyzer_errors_keep_one_contract: each case's calls and error", async () => {
    for (const c of CONTRACT.errors) {
      const { h, end } = await runOne(jobDirs(), c.analyzer, c.run);
      const at = `${c.analyzer} ${JSON.stringify(c.run ?? {})}`;
      expect([at, end.t, h.got.filter((m) => m.t === "call").length]).toEqual([at, "error", c.calls]);
      expect([at, end.error?.code, end.error?.details ?? {}]).toEqual([at, c.error.code, c.error.details]);
      if (c.error.message !== undefined) expect([at, end.error?.message]).toEqual([at, c.error.message]);
    }
  });

  test("an earlier output is replaced, a link there unlinked and never followed", async () => {
    const text = CONTRACT.roundTrip.artifact.text;
    const d = jobDirs();
    writeFileSync(join(d.output, "artifact.json"), "an earlier attempt's, longer than the artifact itself is");
    expect((await runOne(d, "echo")).end.t).toBe("result");
    expect(readFileSync(join(d.output, "artifact.json"), "utf8")).toBe(text);
    if (process.platform === "win32") return;
    const e = jobDirs();
    const away = join(e.input, "away.json");
    writeFileSync(away, "not the plugin's");
    symlinkSync(away, join(e.output, "artifact.json"));
    expect((await runOne(e, "echo")).end.t).toBe("result");
    expect(readFileSync(away, "utf8")).toBe("not the plugin's");
    expect(lstatSync(join(e.output, "artifact.json")).isFile()).toBe(true);
  });

  test("the round trip under the node runtime's permission flags (in/ read, out/ read and write)", async () => {
    const d = jobDirs();
    const flags = ["--permission", `--allow-fs-read=${join(tmp, "pkg")}`, `--allow-fs-read=${d.input}`, `--allow-fs-read=${d.output}`, `--allow-fs-write=${d.output}`];
    const h = start(d, plugin, flags);
    analyzeJob(h, "j1", "echo");
    const end = await h.outcome("j1");
    expect(end).toMatchObject({ t: "result" });
    expect(readFileSync(join(d.output, "artifact.json"), "utf8")).toBe(CONTRACT.roundTrip.artifact.text);
  });

  test("progress reaches the host while the job's own call is pending", async () => {
    const d = jobDirs();
    const h = start(d);
    let pending: number | undefined;
    h.calls["media.pcm"] = (_params, id) => {
      pending = id;
      return undefined;
    };
    analyzeJob(h, "j1", "gated");
    // The gate: the reply goes out only once six reports arrived while the call waits. A
    // runtime that queued them behind the job would never get here (bounded: `next`'s 10 s).
    const asr = (m: { t: string }) => m.t === "progress";
    for (let i = 0; i < 6; i++) await h.next((m) => asr(m) && h.got.filter(asr).length > i);
    expect(pending).toBeDefined();
    h.send({ t: "reply", id: pending!, value: { file: "pcm-1.f32", rate: 16000, channels: 1, frames: 0, startSample: 0 } });
    const end = await h.outcome("j1");
    expect(end).toMatchObject({ t: "result", value: { artifacts: [] } });
    const reports = h.got.filter(asr) as unknown as Array<{ job: string; done: number; unit: string; phase: string; total?: number }>;
    expect(reports.slice(0, 6).map((p) => [p.job, p.done, p.unit, p.phase, "total" in p])).toEqual([1, 2, 3, 4, 5, 6].map((n) => ["j1", n, "seconds", "asr", false]));
  });

  test("no progress after a cancel, a report from the abort listener included", async () => {
    const h = start(jobDirs());
    h.calls["media.pcm"] = () => undefined;
    analyzeJob(h, "j1", "ticker");
    await h.next((m) => m.t === "progress");
    h.send({ t: "cancel", job: "j1" });
    const end = await h.outcome("j1");
    expect(end).toMatchObject({ t: "error", error: { code: "JOB_CANCELLED" } });
    expect(await h.exited).toBe(0);
    // The listener's report (phase `aborted`) is written after the plugin read the cancel.
    expect(h.got.filter((m) => m.t === "progress" && (m as { phase?: string }).phase === "aborted")).toEqual([]);
    expect(h.got.slice(h.got.indexOf(end)).filter((m) => m.t === "progress")).toEqual([]);
  });

  test("no progress after the job has ended (a warm process's timer outlives it)", async () => {
    const d = jobDirs();
    const h = new FakeHost([plugin, "--warm"], { [rootEnvName("in")!]: d.input, [rootEnvName("out")!]: d.output, [rootEnvName("tmp")!]: d.input });
    hosts.push(h);
    analyzeJob(h, "j1", "lingers");
    const end = await h.outcome("j1");
    expect(end).toMatchObject({ t: "result" });
    await h.next((m) => m.t === "ready");
    // The timer (every 5 ms) runs on after the result: asked (`late`, a command job each time,
    // 10 ms apart) until it has ticked three times, bounded at 5 s rather than a job count (a
    // fast host answers 200 jobs before the timer ticks three times); none of its reports was sent.
    const extra = { hostApi: "1.6.0", plugin: { id: "@test/analyzers", version: "0.1.0" }, grants: [], handles: {}, locale: "en", limits: { timeoutS: 10, messageBytes: 1 << 20, pageBytes: 768_000 } };
    let ticks = 0;
    const deadline = Date.now() + 5_000;
    for (let i = 2; ticks < 3 && Date.now() < deadline; i++) {
      await new Promise((r) => setTimeout(r, 10));
      const id = `j${i}`;
      h.start({ id, kind: "plugin.command", kindVersion: 1, attempt: 1, params: { command: "late", args: {}, project: "p1", branch: "main", rev: 1 }, extra } as never);
      ticks = ((await h.outcome(id)) as unknown as { value: { value: number } }).value.value;
    }
    expect(ticks).toBeGreaterThanOrEqual(3);
    expect(h.got.filter((m) => m.t === "progress").length).toBe(1);
  });

  test("a result without artifacts is badResult", async () => {
    const { end } = await runOne(jobDirs(), "answers");
    expect([end.error?.code, end.error?.details]).toEqual(["PLUGIN_PROTOCOL", { reason: "badResult" }]);
  });
});

test("outputNameOk is the Rust rule", () => {
  for (const ok of ["artifact.json", "a", "0-x_y.z", "x".repeat(64), "console.json"]) expect([ok, outputNameOk(ok)]).toEqual([ok, true]);
  for (const bad of ["", "../a", "a/b", "A.json", ".a", "a.", "x".repeat(65), "con", "CON.json", "lpt9.txt", "nul.tar.gz", "a b"]) expect([bad, outputNameOk(bad)]).toEqual([bad, false]);
});
