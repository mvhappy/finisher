// Node loader and A0 run of the worklet build (6F Tasks 3 and 7). The module imports nothing, so
// it instantiates with no import object, as an AudioWorkletGlobalScope would.
// Usage: `import { loadWorklet, Mixer } from "./a0.mjs"`.
//
// Run directly, it runs `a0_equal_in_wasm_worklet_build` (the 12 A0 plans through the worklet
// `.wasm`: wants → JS copies from a SharedArrayBuffer ring into the span slots → render; the
// output is checked against the committed A0 hashes by the native `a0_corpus verify`, which also
// applies the export-only limiter), `plan_swap_cost_recorded`, `abi_guards_refuse_bad_pointers`
// (null, misaligned and overlapping pointers and overflowing sizes answer -2), `wants_honour_cap`
// (`fin_mix_wants` writes at most `cap`, counts the rest, and `fin_mix_wants_max` covers them),
// `seek_to_first_audio_recorded` (priming renders and time to the first audible quantum after a
// seek) and `quantum_cost_recorded` (microseconds per quantum for 0, 1, 4, 8 stretched items of 8,
// printed, not gated). A view of the memory is re-created after every call (calls that allocate,
// and every negative return, may grow it: `arena.rs`). `--exports`
// only lists the exports. Needs the built module (`node scripts/build-wasm.mjs`) and cargo for the
// corpus example; `FIN_A0_CORPUS=<dir>` reuses a dump written by `a0_corpus sources <dir>`.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../../..");
export const wasmDir = () => process.env.FIN_WASM_DIR ?? join(root, "packages/preview/dist/wasm");

export function loadWorklet(dir = wasmDir()) {
  const module = new WebAssembly.Module(readFileSync(join(dir, "fin_wasm_worklet.wasm")));
  const imports = WebAssembly.Module.imports(module);
  if (imports.length) throw new Error(`the worklet module imports ${JSON.stringify(imports)}`);
  const instance = new WebAssembly.Instance(module, {});
  return { module, instance, exports: instance.exports };
}

export const QUANTUM = 128;
/** The worklet's priming step (`PRIME_STEP` in `worklet/mod.rs`), for the records. */
export const PRIME_STEP = 512;
const STATS = ["quanta", "priming", "underrunFrames", "underrunReads", "cursorStalls", "stalledItem", "refusedWindows", "positionLo", "positionHi", "missing", "skippedEffects", "truncatedWants", "nonFinite", "lastPrimed", "words"];

/** One asset's PCM in a SharedArrayBuffer (planar `f32`), as the feeder's ring holds it. */
export function ring(channels, frames, bytes) {
  const planes = new Float32Array(new SharedArrayBuffer(channels * frames * 4));
  if (bytes) planes.set(new Float32Array(bytes.buffer, bytes.byteOffset, channels * frames));
  return { channels, frames, planes };
}

/** A worklet instance driven the way the AudioWorklet does it. */
export class Mixer {
  constructor(exports = loadWorklet().exports) {
    this.x = exports;
  }
  get memory() {
    return this.x.memory.buffer;
  }
  bytes(u8) {
    const ptr = this.x.fin_arena_alloc(u8.length);
    new Uint8Array(this.memory, ptr, u8.length).set(u8);
    return ptr;
  }
  error() {
    const ptr = this.x.fin_arena_alloc(1024);
    const n = this.x.fin_mix_error(ptr, 1024);
    return new TextDecoder().decode(new Uint8Array(this.memory, ptr, Math.min(n, 1024)));
  }
  check(r, what) {
    if (r < 0) throw new Error(`${what}: ${r} ${r === -3 ? this.error() : ""}`);
    return r;
  }
  /** A plan (JSON text) and its sources (`{asset: ring}`); allocates (a plan change). */
  load(planJson, rings) {
    const x = this.x;
    x.fin_arena_reset();
    const plan = new TextEncoder().encode(planJson);
    this.check(x.fin_mix_new(this.bytes(plan), plan.length), "fin_mix_new");
    this.rings = [];
    for (const [asset, r] of Object.entries(rings)) {
      const a = new TextEncoder().encode(asset);
      const id = this.check(x.fin_mix_source(this.bytes(a), a.length, r.channels), "fin_mix_source");
      this.rings[id] = r;
    }
    this.cap = Math.max(1, this.check(x.fin_mix_wants_max(), "fin_mix_wants_max"));
    this.wantsPtr = x.fin_arena_alloc(this.cap * 20);
    this.outL = x.fin_arena_alloc(QUANTUM * 4);
    this.outR = x.fin_arena_alloc(QUANTUM * 4);
    this.statsPtr = x.fin_arena_alloc(STATS.length * 4);
  }
  /** Restarts at timeline sample `sample` (allocates); the wants buffer grows if it must. */
  seek(sample) {
    const x = this.x;
    this.check(x.fin_mix_seek(sample >>> 0, Math.floor(sample / 2 ** 32)), "fin_mix_seek");
    const max = this.check(x.fin_mix_wants_max(), "fin_mix_wants_max");
    if (max > this.cap) {
      this.cap = max;
      this.wantsPtr = x.fin_arena_alloc(this.cap * 20);
    }
  }
  /** wants → window copies → render: the rendered channels, or null while priming. */
  quantum(frames = QUANTUM) {
    const x = this.x;
    const n = this.check(x.fin_mix_wants(this.wantsPtr, this.cap), "fin_mix_wants");
    const w = new Int32Array(this.memory, this.wantsPtr, n * 5);
    this.lastRead = 0;
    for (let i = 0; i < n; i++) {
      const [source, cursor, lo, hi, count] = w.subarray(5 * i, 5 * i + 5);
      this.lastRead += count;
      if (count === 0) continue;
      const ptr = x.fin_mix_window(source, cursor, lo >>> 0, hi, count);
      if (ptr === 0) continue; // refused (a 17th cursor): counted by the mixer
      const r = this.rings[source];
      const at = hi * 2 ** 32 + (lo >>> 0);
      const dst = new Float32Array(this.memory, ptr, r.channels * count);
      dst.fill(0);
      const from = Math.max(0, at);
      const to = Math.min(r.frames, at + count);
      for (let c = 0; c < r.channels && from < to; c++) {
        dst.set(r.planes.subarray(c * r.frames + from, c * r.frames + to), c * count + (from - at));
      }
    }
    const st = this.check(x.fin_mix_render(this.outL, this.outR, frames), "fin_mix_render");
    if (st === 1) return null;
    return [new Float32Array(this.memory, this.outL, frames), new Float32Array(this.memory, this.outR, frames)];
  }
  stats() {
    this.x.fin_mix_stats(this.statsPtr);
    const v = new Uint32Array(this.memory, this.statsPtr, STATS.length);
    return Object.fromEntries(STATS.map((k, i) => [k, v[i]]));
  }
}

function corpusExample(mode, dir) {
  const args = ["run", "-q", "--locked", "-p", "fin-wasm", "--no-default-features", "--features", "worklet", "--example", "a0_corpus", "--", mode, dir];
  const r = spawnSync("cargo", args, { cwd: root, stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" });
  return { ok: r.status === 0, out: r.stdout ?? "" };
}

/** Renders every A0 plan of the dump in `dir` through the worklet, writing `<name>.out.f32`. */
export function renderCorpus(dir, mixer = new Mixer()) {
  const index = JSON.parse(readFileSync(join(dir, "index.json"), "utf8"));
  const stats = {};
  for (const c of index.cases) {
    const rings = {};
    for (const s of c.sources) rings[s.asset] = ring(s.channels, s.frames, readFileSync(join(dir, `${c.name}.${s.asset}.f32`)));
    mixer.load(readFileSync(join(dir, `${c.name}.plan.json`), "utf8"), rings);
    const out = new Float32Array(2 * c.frames);
    let done = 0;
    while (done < c.frames) {
      const n = Math.min(QUANTUM, c.frames - done);
      const q = mixer.quantum(n);
      if (!q) continue;
      out.set(q[0], done);
      out.set(q[1], c.frames + done);
      done += n;
    }
    writeFileSync(join(dir, `${c.name}.out.f32`), new Uint8Array(out.buffer));
    stats[c.name] = mixer.stats();
  }
  return stats;
}

/** The 05-chain item (all four effects over [0, 4)) eight times, `stretched` of them at 3/2. */
/** One plain item over [0, 90) s at speed 2: a deep seek into it primes its pre-roll alone (Batch X), not 2 × the seek of catch-up. */
export function deepPlan() {
  const chain = JSON.parse(readFileSync(join(root, "crates/fin-audio/tests/a0/plans/05-chain.json"), "utf8"));
  const seg = (k) => ({ from: "0", to: "90", [k]: [0, 0], interp: { type: "hold" }, u: [0, 1] });
  const item = { item: "deep", track: "t1", asset: "a4", from: "0", to: "90", sourceFrom: "0", speed: "2", gain: [seg("db")], pan: [seg("pan")] };
  return { ...chain.plan, from: "0", to: "90", items: [item] };
}

export function costPlan(stretched) {
  const chain = JSON.parse(readFileSync(join(root, "crates/fin-audio/tests/a0/plans/05-chain.json"), "utf8"));
  const base = chain.plan.items[0];
  const items = Array.from({ length: 8 }, (_, i) => ({ ...base, item: `c${i}`, sourceFrom: `${i}/2`, speed: i < stretched ? "3/2" : "1" }));
  return { ...chain.plan, items };
}

const percentile = (sorted, p) => sorted[Math.min(sorted.length - 1, Math.floor(p * sorted.length))];

async function main() {
  const { test } = await import("node:test");
  const assert = (await import("node:assert/strict")).default;
  const own = !process.env.FIN_A0_CORPUS;
  // Absolute: the verifier (cargo, run from the repo root) reads the same dump as this process (#419).
  const dir = process.env.FIN_A0_CORPUS ? resolve(process.env.FIN_A0_CORPUS) : mkdtempSync(join(tmpdir(), "fin-wasm-a0-"));
  const a4 = () => {
    const bytes = readFileSync(join(dir, "05-chain.a4.f32"));
    return ring(2, bytes.length / 8, bytes);
  };

  test("a0_equal_in_wasm_worklet_build", () => {
    if (own) assert.ok(corpusExample("sources", dir).ok, "a0_corpus sources");
    const stats = renderCorpus(dir);
    for (const [name, s] of Object.entries(stats)) {
      assert.equal(s.underrunFrames, 0, `${name}: underruns`);
      assert.equal(s.refusedWindows, 0, `${name}: refused windows`);
    }
    const v = corpusExample("verify", dir);
    process.stdout.write(v.out);
    assert.ok(v.ok, "the worklet's A0 outputs equal the committed hashes");
  });

  test("plan_swap_cost_recorded", () => {
    const mixer = new Mixer();
    const json = JSON.stringify(costPlan(8));
    const rings = { a4: a4() };
    const us = [];
    for (let i = 0; i < 20; i++) {
      const t = performance.now();
      mixer.load(json, rings);
      us.push((performance.now() - t) * 1000);
    }
    us.sort((a, b) => a - b);
    console.log(`plan_swap_cost_recorded (wasm, Node ${process.version}): 8 items × 4 effects, 8 stretched: fin_mix_new + fin_mix_source median ${percentile(us, 0.5).toFixed(0)} µs, max ${us.at(-1).toFixed(0)} µs`);
  });

  test("abi_guards_refuse_bad_pointers", () => {
    const m = new Mixer();
    m.load(JSON.stringify(costPlan(1)), { a4: a4() });
    const x = m.x;
    const INVALID = -2;
    const n = QUANTUM;
    assert.equal(x.fin_mix_render(0, m.outR, n), INVALID, "render: null l");
    assert.equal(x.fin_mix_render(m.outL, 0, n), INVALID, "render: null r");
    assert.equal(x.fin_mix_render(m.outL + 2, m.outR, n), INVALID, "render: misaligned l");
    assert.equal(x.fin_mix_render(m.outL, m.outR + 1, n), INVALID, "render: misaligned r");
    assert.equal(x.fin_mix_render(m.outL, m.outL, n), INVALID, "render: l = r");
    assert.equal(x.fin_mix_render(m.outL, m.outL + 4 * (n - 1), n), INVALID, "render: l and r overlap");
    assert.equal(x.fin_mix_render(m.outL + 4 * (n - 1), m.outL, n), INVALID, "render: r and l overlap");
    assert.equal(x.fin_mix_stats(0), INVALID, "stats: null");
    assert.equal(x.fin_mix_stats(m.statsPtr + 2), INVALID, "stats: misaligned");
    assert.equal(x.fin_mix_error(0, 16), INVALID, "error: null");
    assert.equal(x.fin_mix_wants(0, 4), INVALID, "wants: null");
    assert.equal(x.fin_mix_wants(m.wantsPtr + 2, 4), INVALID, "wants: misaligned");
    assert.equal(x.fin_mix_wants(m.wantsPtr, 0x40000000), INVALID, "wants: 20 × cap overflows");
    assert.equal(x.fin_mix_wants(0xfffffff0, 4), INVALID, "wants: the region wraps the address space");
    assert.equal(x.fin_mix_stats(0xfffffff8), INVALID, "stats: the region wraps the address space");
    // Nothing moved: the mixer still plays from its start.
    assert.equal(m.stats().quanta, 0);
    assert.ok(m.quantum(), "a good quantum after the refusals");
    assert.equal(m.stats().underrunFrames, 0);
  });

  test("wants_honour_cap", () => {
    const m = new Mixer();
    m.load(JSON.stringify(costPlan(0)), { a4: a4() });
    const x = m.x;
    const max = x.fin_mix_wants_max();
    assert.ok(max >= 8, `fin_mix_wants_max ${max} covers 8 concurrent items`);
    assert.equal(x.fin_mix_wants(0, 0), 8, "a cap of 0 asks how many");
    assert.equal(m.stats().truncatedWants, 0, "asking truncates nothing");
    assert.equal(x.fin_mix_wants(m.wantsPtr, 3), 3, "never more than cap");
    assert.equal(m.stats().truncatedWants, 5, "the wants past cap are counted");
    assert.equal(x.fin_mix_wants(m.wantsPtr, max), 8, "all of them with fin_mix_wants_max");
  });

  test("seek_to_first_audio_recorded", () => {
    const rows = [];
    const run = (name, plan, at) => {
      const m = new Mixer();
      m.load(JSON.stringify(plan), { a4: a4() });
      m.seek(at);
      const before = m.stats().priming;
      const t = performance.now();
      const prime = [];
      let frames = 0;
      for (;;) {
        const q = performance.now();
        const out = m.quantum();
        if (out) break;
        prime.push((performance.now() - q) * 1000);
        frames += m.lastRead;
        assert.ok(m.lastRead <= PRIME_STEP, `a priming quantum read ${m.lastRead} frames`);
        assert.equal(m.stats().lastPrimed, 1, "the stats say the quantum primed");
      }
      const s = m.stats();
      assert.equal(s.lastPrimed, 0, "the stats say the quantum mixed");
      assert.equal(s.underrunFrames, 0);
      const renders = s.priming - before;
      // Each clipped item primes at most its pre-roll's 24,512 frames through its effects, their
      // input (× speed) and its region's first read, however deep the seek (Batch X: no
      // catch-up from the origin), PRIME_STEP frames per render over every item.
      const speed = (r) => r.split("/").map(Number).reduce((n, d) => n / d);
      const most = plan.items.reduce((sum, it) => sum + 24512 * (speed(it.speed) + 1) + 2048, 0);
      assert.ok(renders <= most / PRIME_STEP + plan.items.length, `${name} at ${at}: ${renders} priming renders`);
      prime.sort((a, b) => a - b);
      const sum = prime.reduce((x, v) => x + v, 0);
      rows.push({
        plan: name,
        seekTo: at,
        primingRenders: renders,
        primedFrames: frames,
        cpuToAudioMs: +(performance.now() - t).toFixed(1),
        pacedToAudioS: +((renders * QUANTUM) / 48000).toFixed(2),
        primeMeanUs: +(sum / Math.max(1, renders)).toFixed(0),
        primeP99Us: +(prime.length ? percentile(prime, 0.99) : 0).toFixed(0),
        primeMaxUs: +(prime.at(-1) ?? 0).toFixed(0),
        usPerFrame: +(sum / Math.max(1, frames)).toFixed(3),
      });
    };
    for (const at of [12000, 48000, 144000]) run("8 at 3/2", costPlan(8), at);
    run("1 at 2", deepPlan(), 60 * 48000);
    console.log(`seek_to_first_audio_recorded (wasm, Node ${process.version}; PRIME_STEP ${PRIME_STEP}; paced = priming renders × one quantum):`);
    console.table(rows);
  });

  test("quantum_cost_recorded", () => {
    const mixer = new Mixer();
    const rings = { a4: a4() };
    const rows = [];
    for (const k of [0, 1, 4, 8]) {
      mixer.load(JSON.stringify(costPlan(k)), rings);
      const quanta = (4 * 48000) / QUANTUM;
      const us = [];
      while (us.length < quanta) {
        const t = performance.now();
        const out = mixer.quantum();
        const dt = (performance.now() - t) * 1000;
        if (out) us.push(dt);
      }
      assert.equal(mixer.stats().underrunFrames, 0);
      us.sort((a, b) => a - b);
      const mean = us.reduce((s, v) => s + v, 0) / us.length;
      rows.push({ stretched: k, of: 8, quanta, meanUs: +mean.toFixed(1), p50Us: +percentile(us, 0.5).toFixed(1), p99Us: +percentile(us, 0.99).toFixed(1), maxUs: +us.at(-1).toFixed(1) });
    }
    console.log(`quantum_cost_recorded (wasm, Node ${process.version}; 8 items × eq+compressor+gate+de-esser over 4 s; wants + copies + render):`);
    console.table(rows);
    if (own) rmSync(dir, { recursive: true, force: true });
  });
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  if (process.argv.includes("--exports")) console.log(`fin-wasm worklet: ${Object.keys(loadWorklet().exports).sort().join(", ")}`);
  else await main();
}
