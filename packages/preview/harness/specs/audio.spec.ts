// 6F Task 14: preview audio in the browser (Decisions 13, 14 and 25). The shipped feeder, rings and
// worklet module run in the harness page (`audio-rows.ts`); a row compares what the live worklet
// played, sample by sample, with the same `.wasm` mixing the whole source directly, which A0 holds
// bit-identical to the native mixer. The A0 row checks the worklet's output against the committed
// A0 hashes themselves (`a0_corpus verify`, native). Timing is recorded, never asserted: the
// budget row passes either way the measurement goes, as long as the player's path follows it.
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type {} from "../harness.ts";
import { expect, type RunningHarness, test } from "../fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");
const RATE = 48_000;
const CHUNK_BYTES = 8 << 20;

/** A 16-bit mono WAV "voice-over": a 220 Hz tone, amplitude-modulated at 3 Hz like speech. */
function writeVoiceOver(path: string, seconds: number): void {
  const frames = seconds * RATE;
  const data = Buffer.alloc(frames * 2);
  for (let i = 0; i < frames; i++) {
    const env = 0.5 + 0.5 * Math.sin((2 * Math.PI * 3 * i) / RATE);
    data.writeInt16LE(Math.round(0.6 * env * Math.sin((2 * Math.PI * 220 * i) / RATE) * 32767), i * 2);
  }
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVE", 8);
  h.write("fmt ", 12);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(RATE, 24);
  h.writeUInt32LE(RATE * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

interface Snapshot {
  rev: number;
  generation: unknown;
  project: { schemaVersion: number; timelines: Array<{ id: string }>; assets: Record<string, unknown> };
}

/** A project of the run's own with the WAV alone on an audio track; its `pcm48` made. */
async function audioOnlyProject(h: RunningHarness, seconds: number): Promise<{ projectId: string; timeline: string; asset: string }> {
  const { projectId } = await h.call<{ projectId: string }>("project.create", { name: "Audio only", rate: "30" });
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const dir = projects.find((p) => p.projectId === projectId)?.dir;
  if (dir === undefined) throw new Error(`project.list has no folder for ${projectId}`);
  const wav = join(dir, "voice-over.wav");
  writeVoiceOver(wav, seconds);
  const probe = await h.call<Record<string, unknown>>("asset.probe", { projectId, path: wav });
  const assetAdd: Record<string, unknown> = { op: "asset.add", id: "$a", kind: probe.kind, location: probe.location, fingerprint: probe.fingerprint };
  for (const k of ["contentHash", "duration", "audio"] as const) if (probe[k] !== undefined) assetAdd[k] = probe[k];
  const snap = await h.call<Snapshot>("snapshot.get", { projectId, branch: "main" });
  const timeline = snap.project.timelines[0]!.id;
  const ops = [assetAdd, { op: "track.add", id: "$t", timeline, kind: "audio" }, { op: "item.insert", id: "$i", track: "$t", at: "0", duration: String(seconds), mode: "overwrite", kind: "clip", asset: "$a", sourceIn: "0" }];
  const tx = { txId: crypto.randomUUID(), author: "harness-fixture", branch: "main", baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops };
  const committed = await h.call<{ bindings: Record<string, string> }>("tx.commit", { projectId, tx, generation: snap.generation });
  const asset = committed.bindings.$a!;
  const pcm = await h.call<{ state: string }>("media.pcm", { projectId, asset });
  if (pcm.state !== "ready") throw new Error(`media.pcm answered ${JSON.stringify(pcm)}`);
  return { projectId, timeline, asset };
}

/** A project of the run's own with a generated clip that has audio (`make_fixture --audio`) on a video track; its 540 proxy made. */
async function avProject(h: RunningHarness, seconds: number): Promise<{ projectId: string; asset: string; proxyKey: string }> {
  const { projectId } = await h.call<{ projectId: string }>("project.create", { name: "Opus proxy", rate: "30" });
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const dir = projects.find((p) => p.projectId === projectId)?.dir;
  if (dir === undefined) throw new Error(`project.list has no folder for ${projectId}`);
  const clip = join(dir, "clip.mp4");
  const args = ["run", "-q", "--locked", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", clip, "--frames", String(30 * seconds), "--size", "160x90", "--rate", "30", "--audio"];
  execFileSync("cargo", args, { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 900_000 });
  const probe = await h.call<Record<string, unknown>>("asset.probe", { projectId, path: clip });
  if (probe.audio === undefined) throw new Error(`the clip probed without audio: ${JSON.stringify(probe)}`);
  const assetAdd: Record<string, unknown> = { op: "asset.add", id: "$a", kind: probe.kind, location: probe.location, fingerprint: probe.fingerprint };
  for (const k of ["contentHash", "duration", "video", "audio"] as const) if (probe[k] !== undefined) assetAdd[k] = probe[k];
  // The wire's `video.displaySize` is the model's `display` (as `project.ts` renames it, #784).
  const video = assetAdd.video as Record<string, unknown> | undefined;
  if (video !== undefined && "displaySize" in video) {
    const { displaySize, ...rest } = video;
    assetAdd.video = { ...rest, display: displaySize };
  }
  const snap = await h.call<Snapshot>("snapshot.get", { projectId, branch: "main" });
  const timeline = snap.project.timelines[0]!.id;
  const ops = [assetAdd, { op: "track.add", id: "$t", timeline, kind: "video" }, { op: "item.insert", id: "$i", track: "$t", at: "0", duration: String(seconds), mode: "overwrite", kind: "clip", asset: "$a", sourceIn: "0" }];
  const tx = { txId: crypto.randomUUID(), author: "harness-fixture", branch: "main", baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops };
  const committed = await h.call<{ bindings: Record<string, string> }>("tx.commit", { projectId, tx, generation: snap.generation });
  const asset = committed.bindings.$a!;
  const proxy = await h.call<{ state: string; key: string }>("media.proxy", { projectId, asset, tier: "540", codec: "av1" });
  if (proxy.state !== "ready") throw new Error(`media.proxy answered ${JSON.stringify(proxy)}`);
  return { projectId, asset, proxyKey: proxy.key };
}

function corpus(mode: "sources" | "verify", dir: string): { ok: boolean; out: string } {
  const args = ["run", "-q", "--locked", "--release", "-p", "fin-wasm", "--no-default-features", "--features", "worklet", "--example", "a0_corpus", "--", mode, dir];
  const r = spawnSync("cargo", args, { cwd: repo, stdio: ["ignore", "pipe", "pipe"], encoding: "utf8", timeout: 900_000 });
  return { ok: r.status === 0, out: `${r.stdout ?? ""}${r.stderr ?? ""}` };
}

/** Planar `f32` (`L` then `R`) as `pcm48`'s interleaved chunks. */
function chunksOf(planar: Buffer, channels: number): Buffer[] {
  const f = new Float32Array(planar.buffer, planar.byteOffset, planar.byteLength / 4);
  const frames = f.length / channels;
  const inter = new Float32Array(f.length);
  for (let i = 0; i < frames; i++) for (let c = 0; c < channels; c++) inter[i * channels + c] = f[c * frames + i]!;
  const bytes = Buffer.from(inter.buffer);
  const out: Buffer[] = [];
  for (let at = 0; at < bytes.length; at += CHUNK_BYTES) out.push(bytes.subarray(at, Math.min(bytes.length, at + CHUNK_BYTES)));
  return out.length > 0 ? out : [Buffer.alloc(0)];
}

test.describe("preview audio", () => {
  test("feeder_to_worklet_to_rust", async ({ opened }, info) => {
    const r = await opened.page.evaluate(() => window.__harness.audio.feederToWorklet());
    info.annotations.push({ type: "audio", description: JSON.stringify(r) });
    expect(r.stats.underrunFrames).toBe(0);
    expect(r.compared.frames).toBe(3 * RATE);
    // The live path renders the tone exactly as the direct mix: no sample differs.
    expect(r.compared.mismatches, JSON.stringify(r.compared)).toBe(0);
    expect(r.compared.rms).toBeGreaterThan(0.2);
  });

  test("plays_audio_only_timeline", async ({ opened, harness }, info) => {
    const seconds = 3;
    const { projectId, timeline, asset } = await audioOnlyProject(harness, seconds);
    const page = opened.page;
    await page.exposeFunction("__finTicket", () => harness.ticket());
    await page.exposeFunction("__finMediaPcm", (p: unknown) => harness.call("media.pcm", p));
    const r = await page.evaluate((o) => window.__harness.audio.audioOnly(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId, timeline, asset, seconds: String(seconds) });
    info.annotations.push({ type: "audio", description: JSON.stringify(r) });
    expect(r.sourceFrames).toBe(seconds * RATE);
    expect(r.reads).toBeGreaterThan(0);
    expect(r.stats.underrunFrames).toBe(0);
    expect(r.stats.missing).toBe(0);
    // Audible, and sample-exact against the mix of the same `pcm48`.
    expect(r.compared.rms).toBeGreaterThan(0.05);
    expect(r.compared.mismatches, JSON.stringify(r.compared)).toBe(0);
  });

  test("worklet_a0_equal_native_on_pcm48", async ({ opened }, info) => {
    test.setTimeout(1_200_000);
    const dir = mkdtempSync(join(process.env.FIN_PREVIEW_TARGET ?? tmpdir(), "fin-a0-pcm48-"));
    try {
      const dumped = corpus("sources", dir);
      expect(dumped.ok, dumped.out).toBe(true);
      const index = JSON.parse(readFileSync(join(dir, "index.json"), "utf8")) as { cases: Array<{ name: string; frames: number; sources: Array<{ asset: string; channels: number; frames: number }> }> };
      const page = opened.page;
      await page.route("**/harness/a0/**", (route) => {
        const [name, asset, file] = new URL(route.request().url()).pathname.split("/").slice(-3) as [string, string, string];
        const c = index.cases.find((x) => x.name === name);
        const s = c?.sources.find((x) => x.asset === asset);
        const i = Number(/^chunk-(\d{6})\.f32$/.exec(file)?.[1] ?? Number.NaN);
        const chunks = s === undefined ? [] : chunksOf(readFileSync(join(dir, `${name}.${asset}.f32`)), s.channels);
        const body = chunks[i];
        return body === undefined ? route.fulfill({ status: 404, body: "" }) : route.fulfill({ status: 200, body, contentType: "application/octet-stream" });
      });
      await page.route("**/harness/a0-out/**", (route) => {
        const name = new URL(route.request().url()).pathname.split("/").at(-1)!;
        writeFileSync(join(dir, `${name}.out.f32`), route.request().postDataBuffer()!);
        return route.fulfill({ status: 204 });
      });
      const rows = [];
      for (const c of index.cases) {
        const plan = readFileSync(join(dir, `${c.name}.plan.json`), "utf8");
        const r = await page.evaluate((o) => window.__harness.audio.a0Case(o), { name: c.name, plan, sources: c.sources.map((s) => ({ asset: s.asset, channels: s.channels })), frames: c.frames });
        expect(r.captured, `${c.name}: frames played`).toBeGreaterThanOrEqual(c.frames);
        expect(r.stats.underrunFrames, `${c.name}: underruns`).toBe(0);
        expect(r.stats.refusedWindows, `${c.name}: refused windows`).toBe(0);
        rows.push({ case: c.name, frames: c.frames, priming: r.stats.priming });
      }
      info.annotations.push({ type: "a0", description: JSON.stringify(rows) });
      const verified = corpus("verify", dir);
      console.log(verified.out);
      expect(verified.ok, `the live worklet's A0 outputs equal the committed hashes:\n${verified.out}`).toBe(true);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("decoded_opus_informational", async ({ opened, harness }, info) => {
    test.setTimeout(900_000);
    const { projectId, asset, proxyKey } = await avProject(harness, 3);
    const page = opened.page;
    await page.exposeFunction("__finTicket", () => harness.ticket());
    await page.exposeFunction("__finMediaPcm", (p: unknown) => harness.call("media.pcm", p));
    const r = await page.evaluate((o) => window.__harness.audio.decodedOpus(o), { ws: `${harness.origin.replace(/^http/, "ws")}/rpc`, projectId, asset, proxyKey });
    info.annotations.push({ type: "decoded-opus", description: JSON.stringify(r) });
    test.skip(typeof r.skipped === "string", `Decision 25's decoded-Opus row needs WebCodecs Opus: ${String(r.skipped)}`);
    console.log(`decoded_opus_informational (Decision 25; loudness informational): ${JSON.stringify(r)}; loudness Δ ${(Number(r.loudnessDecoded) - Number(r.loudnessPcm48)).toFixed(3)} LU`);
    // The proxy's edit list, applied by our code to the browser's decode, lines the audio up with
    // the asset's pcm48 to the sample, at the same length.
    expect(r.lag).toBe(0);
    expect(r.decodedFrames).toBe(r.pcm48Frames);
    expect(Number(r.priming)).toBeGreaterThan(0);
  });

  test("quantum_budget_and_mix_ahead_switch", async ({ opened }, info) => {
    test.setTimeout(900_000);
    const chain = readFileSync(join(repo, "crates/fin-audio/tests/a0/plans/05-chain.json"), "utf8");
    const r = (await opened.page.evaluate((o) => window.__harness.audio.budget(o), { chain })) as {
      rows: Array<Record<string, unknown>>;
      clock: boolean;
      p99Us: number;
      budgetUs: number;
      audioPath: string;
      mixAhead: { vsWorklet: { mismatches: number; frames: number }; vsDirect: { mismatches: number; frames: number }; underrunFrames: number; workletUnderrunFrames: number };
    };
    info.annotations.push({ type: "quantum-budget", description: JSON.stringify(r) });
    console.log(`quantum_budget_and_mix_ahead_switch: 8 items × eq+compressor+gate+de-esser; ${r.clock ? "measured in the worklet" : "the worklet scope has no clock: measured in the page"}`);
    console.table(r.rows);
    console.log(`8 stretched: p99 ${r.p99Us.toFixed(1)} µs against ${r.budgetUs} µs → audioPath: ${r.audioPath}`);
    // The costs are recorded, never gated: a loaded host passes the budget and that is mix-ahead's
    // case. The rule that turns them into a path is unit-tested with injected costs (feeder.test.ts
    // "mix-ahead"); switching a playing player is Task 16's (`PlayerReport.audioPath`).
    expect(r.rows.map((x) => x.quanta)).toEqual([3750, 3750, 3750, 3750]);
    // What is checked here: mix-ahead plays exactly what the worklet mixes (and the direct mix),
    // without an underrun, whichever path this machine would take.
    expect(r.mixAhead.underrunFrames).toBe(0);
    expect(r.mixAhead.workletUnderrunFrames).toBe(0);
    expect(r.mixAhead.vsWorklet.mismatches, JSON.stringify(r.mixAhead.vsWorklet)).toBe(0);
    expect(r.mixAhead.vsDirect.mismatches, JSON.stringify(r.mixAhead.vsDirect)).toBe(0);
  });
});
