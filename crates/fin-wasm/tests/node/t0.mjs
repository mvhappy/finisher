// Node loader and T0 checks for the main (render-worker) build: Task 4's session plan hashes;
// the raster corpus of Task 10 extends this.
// Usage: `import { loadMain } from "./t0.mjs"`; run directly (`node crates/fin-wasm/tests/node/t0.mjs`,
// after `node scripts/build-wasm.mjs`), it runs the checks below under `node:test`.
import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const crate = resolve(here, "../..");
export const wasmDir = () => process.env.FIN_WASM_DIR ?? resolve(here, "../../../../packages/preview/dist/wasm");

/** The wasm-bindgen glue with the module instantiated synchronously (no fetch, no WebGPU needed). */
export async function loadMain(dir = wasmDir()) {
  const glue = await import(pathToFileURL(join(dir, "fin_wasm.js")).href);
  glue.initSync({ module: readFileSync(join(dir, "fin_wasm_bg.wasm")) });
  return glue;
}

/**
 * The session golden (`tests/session_plans.json`, checked natively against `fin_core` by
 * `tests/session.rs`) and its 4C corpus project as `snapshot.get` would send it.
 */
export function sessionGolden() {
  const golden = JSON.parse(readFileSync(join(crate, "tests/session_plans.json"), "utf8"));
  const file = join(crate, "../fin-core/tests/eval_corpus/projects", `${golden.case}.json`);
  const project = JSON.stringify(JSON.parse(readFileSync(file, "utf8")).project);
  return { golden, project };
}

/** A `CommittedTx` at `rev` with no ops (enough to reach the rev check, and to apply). */
const emptyTx = (rev) =>
  JSON.stringify({
    rev,
    tx: { txId: `t${rev}`, author: "test", branch: "main", baseRev: rev - 1, schemaVersion: 7, ops: [] },
    diff: { changes: [], shifts: [] },
    bindings: {},
  });

/** What `f()` throws. */
function thrown(f) {
  try {
    f();
  } catch (e) {
    return e;
  }
  throw new Error("expected a throw");
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const { test } = await import("node:test");
  const { default: assert } = await import("node:assert/strict");
  const wasm = await loadMain();

  test("node_session_exports_present", () => {
    assert.equal(typeof wasm.version(), "string");
    assert.equal(typeof wasm.Session, "function", "the main build exports the Session class");
    assert.equal(typeof wasm.Session.fromSnapshot, "function");
    for (const m of ["apply", "frameJson", "frameHash", "audioJson", "audioHash", "stateHash", "free"]) {
      assert.equal(typeof wasm.Session.prototype[m], "function", `Session.prototype.${m}`);
    }
    for (const g of ["rev", "generation"]) {
      assert.equal(typeof Object.getOwnPropertyDescriptor(wasm.Session.prototype, g)?.get, "function", `Session.${g}`);
    }
  });

  test("plan_hashes_equal_under_wasm", () => {
    const { golden, project } = sessionGolden();
    assert.equal(golden.frames.length, 12);
    const s = wasm.Session.fromSnapshot(project, 7, undefined);
    try {
      assert.equal(s.rev, 7);
      assert.equal(s.generation, undefined);
      for (const { t, blake3 } of golden.frames) assert.equal(s.frameHash(golden.timeline, t), blake3, `t=${t}`);
      for (const { range: [from, to], blake3 } of golden.audio) assert.equal(s.audioHash(golden.timeline, from, to), blake3, `${from}..${to}`);
      // The plan JSON is the plan hashed.
      const plan = JSON.parse(s.frameJson(golden.timeline, golden.frames[2].t));
      assert.equal(plan.timeline, golden.timeline);
      assert.equal(plan.t, golden.frames[2].t);
    } finally {
      s.free();
    }
  });

  test("session_errors_are_structured", () => {
    const { project } = sessionGolden();
    const bad = thrown(() => wasm.Session.fromSnapshot("{", 0, undefined));
    assert.equal(bad.code, "INVALID_FORMAT");
    assert.equal(typeof bad.message, "string");
    assert.ok("details" in bad);
    assert.equal(thrown(() => wasm.Session.fromSnapshot(project, 1.5, undefined)).code, "INVALID_FORMAT");
    const s = wasm.Session.fromSnapshot(project, 7, JSON.stringify({ incarnation: "i", n: 2 }));
    try {
      assert.deepEqual(JSON.parse(s.generation), { incarnation: "i", n: 2 });
      const gap = thrown(() => s.apply(emptyTx(9)));
      assert.equal(gap.code, "REV_GAP");
      assert.deepEqual(gap.details, { have: 7, got: 9 });
      assert.match(gap.fix, /snapshot\.get/);
      assert.equal(s.rev, 7);
      assert.equal(thrown(() => s.frameHash("tl1", "1.5")).code, "INVALID_TIME");
      assert.equal(s.apply(emptyTx(8)), 8);
      assert.equal(s.rev, 8);
    } finally {
      s.free();
    }
  });
}
