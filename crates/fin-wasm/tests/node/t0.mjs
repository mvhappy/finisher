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
 * `tests/session.rs`), its 4C corpus project as `snapshot.get` would send it, and that project's
 * `schemaVersion` (the one transactions against it carry).
 */
export function sessionGolden() {
  const golden = JSON.parse(readFileSync(join(crate, "tests/session_plans.json"), "utf8"));
  const file = join(crate, "../fin-core/tests/eval_corpus/projects", `${golden.case}.json`);
  const parsed = JSON.parse(readFileSync(file, "utf8")).project;
  return { golden, project: JSON.stringify(parsed), schemaVersion: parsed.schemaVersion };
}

/**
 * A `CommittedTx` at `rev` with no ops (enough to reach the rev check, and to apply), at the
 * fixture project's `schemaVersion`; `bindings` defaults to none.
 */
const emptyTx = (rev, schemaVersion, bindings = {}) =>
  JSON.stringify({
    rev,
    tx: { txId: `t${rev}`, author: "test", branch: "main", baseRev: rev - 1, schemaVersion, ops: [] },
    diff: { changes: [], shifts: [] },
    bindings,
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
    assert.equal(typeof wasm.schemaVersion(), "number", "the model schema the build writes at (#720)");
    assert.equal(typeof wasm.Session, "function", "the main build exports the Session class");
    assert.equal(typeof wasm.Session.fromSnapshot, "function");
    for (const m of ["apply", "frameJson", "frameHash", "audioJson", "audioHash", "stateHash", "free"]) {
      assert.equal(typeof wasm.Session.prototype[m], "function", `Session.prototype.${m}`);
    }
    for (const g of ["rev", "generation"]) {
      assert.equal(typeof Object.getOwnPropertyDescriptor(wasm.Session.prototype, g)?.get, "function", `Session.${g}`);
    }
    // Task 5: the fetched fonts and the session's measurer over them.
    assert.equal(typeof wasm.Session.prototype.setFonts, "function", "Session.prototype.setFonts");
    assert.equal(typeof wasm.FetchedFonts, "function", "the main build exports the FetchedFonts class");
    for (const m of ["insert", "has", "free"]) assert.equal(typeof wasm.FetchedFonts.prototype[m], "function", `FetchedFonts.prototype.${m}`);
    assert.equal(typeof Object.getOwnPropertyDescriptor(wasm.FetchedFonts.prototype, "size")?.get, "function", "FetchedFonts.size");
  });

  test("fonts_measure_equal_under_wasm", () => {
    // Task 5: `tests/golden/fonts.json` (checked natively against fin-text over a font cache by
    // `tests/fonts.rs`): the caption case measured with fetched fonts gives the same plan hashes.
    const golden = JSON.parse(readFileSync(join(crate, "tests/golden/fonts.json"), "utf8"));
    const fonts = new wasm.FetchedFonts();
    const s = wasm.Session.fromSnapshot(JSON.stringify(golden.project), 1, undefined);
    try {
      const files = golden.fonts.map((f) => ({ sha256: f.sha256, bytes: new Uint8Array(Buffer.from(f.bytes, "base64")) }));
      // Bytes under another file's name: refused, nothing kept.
      const bad = thrown(() => fonts.insert(files[1].sha256, files[0].bytes));
      assert.equal(bad.code, "FONT_FETCH_FAILED");
      assert.deepEqual(bad.details, { sha256: files[1].sha256, got: files[0].sha256, reason: "hashMismatch" });
      assert.equal(thrown(() => fonts.insert(files[0].sha256.toUpperCase(), files[0].bytes)).code, "INVALID_FORMAT");
      assert.equal(fonts.size, 0);
      // Without fonts the captions are unmeasured; with them, the native plans exactly.
      const t0 = golden.frames.find((f) => f.t === "1/4");
      assert.notEqual(s.frameHash(golden.timeline, t0.t), t0.blake3, "unmeasured differs");
      for (const f of files) fonts.insert(f.sha256, f.bytes);
      assert.equal(fonts.size, files.length);
      assert.ok(fonts.has(files[0].sha256));
      s.setFonts(fonts);
      for (const { t, blake3 } of golden.frames) assert.equal(s.frameHash(golden.timeline, t), blake3, `t=${t}`);
      const plan = JSON.parse(s.frameJson(golden.timeline, t0.t));
      const caption = plan.layers.find((l) => l.kind === "caption");
      assert.ok(caption?.caption.layout, "the caption is measured");
      // The JS object stays the caller's: it can be used (and set) again.
      assert.equal(fonts.size, files.length);
    } finally {
      s.free();
      fonts.free();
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
    const { project, schemaVersion } = sessionGolden();
    const bad = thrown(() => wasm.Session.fromSnapshot("{", 0, undefined));
    assert.equal(bad.code, "INVALID_FORMAT");
    assert.equal(typeof bad.message, "string");
    assert.ok("details" in bad);
    assert.equal(thrown(() => wasm.Session.fromSnapshot(project, 1.5, undefined)).code, "INVALID_FORMAT");
    const s = wasm.Session.fromSnapshot(project, 7, JSON.stringify({ incarnation: "i", n: 2 }));
    try {
      assert.deepEqual(JSON.parse(s.generation), { incarnation: "i", n: 2 });
      const gap = thrown(() => s.apply(emptyTx(9, schemaVersion)));
      assert.equal(gap.code, "REV_GAP");
      assert.deepEqual(gap.details, { have: 7, got: 9 });
      assert.match(gap.fix, /snapshot\.get/);
      assert.equal(s.rev, 7);
      assert.equal(thrown(() => s.frameHash("tl1", "1.5")).code, "INVALID_TIME");
      assert.equal(s.apply(emptyTx(8, schemaVersion)), 8);
      assert.equal(s.rev, 8);
      // A replay failure keeps fin-core's code and details but carries the client's fix.
      const before = s.stateHash();
      const failed = thrown(() => s.apply(emptyTx(9, schemaVersion, { $bogus: "clip-bogus" })));
      assert.equal(failed.code, "REPLAY_FAILED");
      assert.equal(failed.details.txId, "t9");
      assert.equal(typeof failed.details.cause?.code, "string");
      assert.match(failed.fix, /snapshot\.get/);
      assert.doesNotMatch(failed.fix, /backup/);
      assert.equal(s.rev, 8);
      assert.equal(s.stateHash(), before);
    } finally {
      s.free();
    }
  });

  test("pending_json_contract", () => {
    // #321 (arch D50): the JSON the pending-transaction calls take and give, under wasm.
    const { golden, project, schemaVersion } = sessionGolden();
    const s = wasm.Session.fromSnapshot(project, 7, JSON.stringify({ incarnation: "i", n: 2 }));
    const marker = (at) => ({ op: "marker.add", id: "$m", timeline: golden.timeline, at, label: "x" });
    const proposal = (txId, ops) => JSON.stringify({ txId, author: "test", branch: "main", schemaVersion, ops });
    try {
      for (const m of ["propose", "withdraw", "pending", "pendingBindings", "sendForm", "markSent", "reject", "takeEvents", "speculativeHash"]) {
        assert.equal(typeof wasm.Session.prototype[m], "function", `Session.prototype.${m}`);
      }
      const committed = s.stateHash();
      const out = JSON.parse(s.propose(proposal("p1", [marker("1")])));
      assert.deepEqual(Object.keys(out).sort(), ["bindings", "txId"]);
      assert.equal(out.txId, "p1");
      const id = out.bindings.$m;
      assert.equal(typeof id, "string");
      assert.deepEqual(JSON.parse(s.pendingBindings("p1")), { $m: id });
      assert.equal(s.pendingBindings("nope"), undefined);
      const rows = JSON.parse(s.pending());
      assert.equal(rows.length, 1);
      assert.deepEqual({ ...rows[0], argsHash: undefined }, { txId: "p1", state: "queued", argsHash: undefined, proposedRev: 7 });
      assert.match(rows[0].argsHash, /^blake3:[0-9a-f]{64}$/);
      assert.equal(s.stateHash(), committed, "the state hash stays the committed one");
      assert.notEqual(s.speculativeHash(), committed);
      // A bare speculative id is refused with a structured error pointing at {pending, placeholder}.
      const bad = thrown(() => s.propose(proposal("p2", [{ op: "marker.set", marker: id, path: "label", value: "y" }])));
      assert.equal(bad.code, "INVALID_REQUEST");
      assert.equal(typeof bad.message, "string");
      assert.deepEqual(bad.details, { id, pending: "p1", placeholder: "$m" });
      assert.match(bad.fix, /"pending": "p1", "placeholder": "\$m"/);
      assert.equal(JSON.parse(s.pending()).length, 1, "nothing queued");
      // The send form, and markSent returning those bytes.
      const form = s.sendForm("p1");
      const parsed = JSON.parse(form);
      assert.equal(parsed.tx.txId, "p1");
      assert.equal(parsed.tx.baseRev, 7);
      assert.equal(parsed.tx.argsHash, rows[0].argsHash);
      assert.deepEqual(parsed.tx.ops, [marker("1")], "placeholders are kept for the server to bind");
      assert.deepEqual(parsed.generation, { incarnation: "i", n: 2 });
      assert.equal(s.markSent("p1"), form);
      assert.equal(s.sendForm("p1"), form);
      assert.equal(JSON.parse(s.pending())[0].state, "sent");
      assert.equal(thrown(() => s.markSent("p1")).code, "INVALID_REQUEST");
      assert.deepEqual(JSON.parse(s.takeEvents()), []);
      // Its own record resolves it.
      // Replay checks the bindings against the ids the record allocates: the same id here.
      const real = id;
      const item = JSON.stringify({ rev: 8, tx: parsed.tx, diff: { changes: [], shifts: [] }, bindings: { $m: real } });
      assert.equal(s.apply(item), 8);
      assert.deepEqual(JSON.parse(s.takeEvents()), [{ type: "resolved", txId: "p1", rev: 8, bindings: { $m: real } }]);
      assert.deepEqual(JSON.parse(s.takeEvents()), [], "drained once");
      assert.deepEqual(JSON.parse(s.pending()), []);
      assert.equal(s.speculativeHash(), s.stateHash());
      assert.equal(thrown(() => s.propose(proposal("p1", [marker("1")]))).code, "IDEM_KEY_REUSED");
      assert.equal(thrown(() => s.withdraw("p1")).code, "NOT_FOUND");
      // #321 Task 4: the server's refusal of the sent one drops it; a queued one is not sent.
      s.propose(proposal("p3", [marker("2")]));
      s.markSent("p3");
      s.propose(proposal("p4", [marker("3")]));
      assert.equal(thrown(() => s.reject("p4", JSON.stringify({ code: "X", message: "m", details: {} }))).code, "INVALID_REQUEST");
      assert.equal(thrown(() => s.reject("p3", "not json")).code, "INVALID_FORMAT");
      const refusal = { code: "POLICY_DENIED", message: "refused", details: { why: "test" } };
      assert.equal(s.reject("p3", JSON.stringify(refusal)), undefined);
      const events = JSON.parse(s.takeEvents());
      assert.deepEqual(events[0], { type: "dropped", txId: "p3", error: refusal });
      assert.deepEqual(events[1], { type: "rebased", txId: "p4" });
      assert.deepEqual(JSON.parse(s.pending()).map((r) => [r.txId, r.state]), [["p4", "queued"]]);
    } finally {
      s.free();
    }
  });

  test("transient_json_contract", () => {
    // #321 Task 6: a drag's overlay is drawn only, in neither hash, never queued or reported.
    const { golden, project } = sessionGolden();
    const s = wasm.Session.fromSnapshot(project, 7, undefined);
    const marker = { op: "marker.add", id: "$m", timeline: golden.timeline, at: "1", label: "x" };
    try {
      const hashes = () => [s.stateHash(), s.speculativeHash()];
      const before = hashes();
      const frame = () => s.frameHash(golden.timeline, "15/2");
      const shown = frame();
      // c2 [4, 8) shortened by 1 s: c3 rides in from 7 s.
      const trim = { op: "item.trim", item: "c2", edge: "end", delta: "-1", mode: "ripple", alone: false };
      assert.equal(s.setTransient("self", JSON.stringify([trim])), undefined);
      assert.notEqual(frame(), shown, "the overlay is drawn");
      assert.deepEqual(hashes(), before);
      s.setTransient("self", JSON.stringify([marker]));
      assert.equal(frame(), shown, "replaced, not stacked");
      assert.deepEqual(JSON.parse(s.pending()), []);
      assert.deepEqual(JSON.parse(s.takeEvents()), []);
      const large = thrown(() => s.setTransient("self", JSON.stringify(Array(17).fill(marker))));
      assert.equal(large.code, "TRANSIENT_TOO_LARGE");
      assert.deepEqual(large.details, { limit: 16, have: 17, what: "ops" });
      const heavy = thrown(() => s.setTransient("self", " ".repeat(16385)));
      assert.equal(heavy.code, "TRANSIENT_TOO_LARGE");
      assert.deepEqual(heavy.details, { limit: 16384, have: 16385, what: "bytes" });
      for (let k = 1; k < 8; k++) s.setTransient(`k${k}`, "[]");
      const full = thrown(() => s.setTransient("k8", "[]"));
      assert.equal(full.code, "PENDING_FULL");
      assert.deepEqual(full.details, { limit: 8, have: 9, what: "overlays" });
      assert.equal(thrown(() => s.setTransient("self", "{")).code, "INVALID_FORMAT");
      s.setTransient("self", JSON.stringify([trim]));
      assert.notEqual(frame(), shown);
      assert.equal(s.clearTransient("self"), undefined);
      assert.equal(frame(), shown, "gone once cleared");
      assert.equal(s.clearTransient("nobody"), undefined);
      assert.deepEqual(hashes(), before);
    } finally {
      s.free();
    }
  });

  test("revisions_stay_safe_integers", () => {
    const { project, schemaVersion } = sessionGolden();
    const MAX = Number.MAX_SAFE_INTEGER;
    assert.equal(thrown(() => wasm.Session.fromSnapshot(project, MAX + 1, undefined)).code, "INVALID_FORMAT");
    const s = wasm.Session.fromSnapshot(project, MAX, undefined);
    try {
      assert.equal(s.rev, MAX);
      assert.ok(Number.isSafeInteger(s.rev));
      const before = s.stateHash();
      // 2^53 (the next rev) and 2^53 + 1 (which a JS number cannot even hold) as the server's text.
      for (const rev of ["9007199254740992", "9007199254740993"]) {
        const item = emptyTx(2 ** 53, schemaVersion).replace('"rev":9007199254740992,', `"rev":${rev},`);
        const e = thrown(() => s.apply(item));
        assert.equal(e.code, "INVALID_FORMAT", `rev ${rev}`);
        assert.equal(e.details.what, "rev");
        assert.equal(s.rev, MAX, "an unsafe item is refused before replay");
        assert.ok(Number.isSafeInteger(s.rev));
        assert.equal(s.stateHash(), before);
      }
    } finally {
      s.free();
    }
  });
}

// Task 10: `raster_hashes_equal_under_wasm`: the raster corpus of `tests/rasters.rs` (its bytes in
// `tests/golden/rasters.json`) drawn by the main build's `rasterImage`/`rasterSvg`: every T0 case
// (PNG, WebP) equals its committed BLAKE3; JPEG and SVG (per architecture, 6D Decision 25) are
// printed for wasm32, informational. The SVG cases draw under a pass of their own bytes.
export const rastersGolden = () => JSON.parse(readFileSync(resolve(here, "../golden/rasters.json"), "utf8"));

/** One line per case; throws on the first T0 mismatch. */
export function rasterHashesEqualUnderWasm(wasm, golden = rastersGolden()) {
  const lines = [];
  for (const c of golden.cases) {
    const bytes = new Uint8Array(Buffer.from(c.bytes, "base64"));
    const r =
      c.kind === "svg"
        ? wasm.rasterSvg(bytes, JSON.stringify({ state: "pass", blake3: c.bytesBlake3, raster: c.checked }), c.scale)
        : wasm.rasterImage(bytes);
    const hash = wasm.blake3Hex(r.rgba);
    if (r.width !== c.width || r.height !== c.height) throw new Error(`${c.name}: ${r.width}×${r.height}, the golden has ${c.width}×${c.height}`);
    if (c.kind === "image" && r.colour !== c.colour) throw new Error(`${c.name}: colour ${r.colour}, the golden has ${c.colour}`);
    if (c.tier === "T0") {
      if (hash !== c.blake3) throw new Error(`raster_hashes_equal_under_wasm: ${c.name}: ${hash}, the committed T0 hash is ${c.blake3}`);
      lines.push(`ok ${c.name} T0 ${hash}`);
    } else {
      lines.push(`info ${c.name} wasm32 ${hash} (x86_64 ${c.arch?.x86_64 ?? "?"})`);
    }
  }
  return lines;
}

// #860: `caption_rasters_equal_under_wasm`: the caption cases of `tests/rasters.rs` (their pinned
// projects and raster hashes in `tests/golden/captions.json`, the font files in `fonts.json`),
// measured by the session, requested through `captionRequestsJson` and drawn by `rasterCaption`
// at the scale `captionRasterScale` gives for the layer's frame (as the compositor's walk meets
// it: a nested group's children and mattes at its timeline's resolution) and the golden's output
// size: every scale, block and word quad equals the golden's (T0).
export const captionsGolden = () => JSON.parse(readFileSync(resolve(here, "../golden/captions.json"), "utf8"));

/** The fewest caption rasters the golden must hold (the native run draws more). */
export const MIN_CAPTION_RASTERS = 300;

/** Every caption layer of `plan` by item, with the frame it is drawn in. */
function captionLayers(plan) {
  const found = new Map();
  const walk = (layers, mattes, frame) => {
    for (const l of [...layers, ...Object.values(mattes ?? {}).flat()]) {
      if (l.nested && l.children) walk(l.children, l.nested.mattes, l.nested.resolution);
      if (l.caption && !found.has(l.item)) found.set(l.item, { layer: l, frame });
    }
  };
  walk(plan.layers, plan.mattes, plan.resolution);
  return found;
}

/** One line per case and the rasters drawn; throws on the first mismatch. */
export function captionRastersEqualUnderWasm(wasm, golden = captionsGolden()) {
  const files = JSON.parse(readFileSync(resolve(here, "../golden/fonts.json"), "utf8")).fonts;
  const fonts = new wasm.FetchedFonts();
  const lines = [];
  let drawn = 0;
  try {
    for (const f of files) fonts.insert(f.sha256, new Uint8Array(Buffer.from(f.bytes, "base64")));
    for (const c of golden.cases) {
      const s = wasm.Session.fromSnapshot(JSON.stringify(c.project), 1, undefined);
      try {
        s.setFonts(fonts);
        let n = 0;
        for (const e of golden.rasters[c.case] ?? []) {
          const planJson = s.frameJson(c.timeline, e.t);
          const found = captionLayers(JSON.parse(planJson)).get(e.item);
          const request = JSON.parse(s.captionRequestsJson(planJson))[e.item];
          if (found === undefined || request === undefined) throw new Error(`${c.case} t=${e.t} ${e.item}: no measured caption`);
          const { layer, frame } = found;
          const [sx, sy] = e.layerScale === undefined ? layer.transform.scale : [e.layerScale, e.layerScale];
          const scale = wasm.captionRasterScale(frame.width, frame.height, e.out[0], e.out[1], sx, sy);
          const at = `${c.case} t=${e.t} ${e.item} out ${e.out}`;
          if (scale !== e.scale) throw new Error(`${at}: scale ${scale}, the golden has ${e.scale}`);
          const r = wasm.rasterCaption(JSON.stringify(layer.caption), JSON.stringify(request), fonts, scale, e.quads);
          if (r.width !== e.width || r.height !== e.height) throw new Error(`${at}: ${r.width}×${r.height}, the golden has ${e.width}×${e.height}`);
          if (r.origin[0] !== e.origin[0] || r.origin[1] !== e.origin[1]) throw new Error(`${at}: origin ${r.origin}, the golden has ${e.origin}`);
          const hash = wasm.blake3Hex(r.rgba);
          if (hash !== e.blake3) throw new Error(`caption_rasters_equal_under_wasm: ${at}: ${hash}, the committed T0 hash is ${e.blake3}`);
          const quads = r.quads.map((q) => wasm.blake3Hex(q.rgba));
          if (JSON.stringify(quads) !== JSON.stringify(e.quadHashes ?? [])) throw new Error(`${at}: word quads ${quads}, the golden has ${e.quadHashes}`);
          // Keys in the golden's (sorted) order.
          const meta = r.quads.map((q) => ({ centre: [...q.centre], height: q.height, rect: [...q.rect], width: q.width, word: q.word }));
          if (JSON.stringify(meta) !== JSON.stringify(e.quadMeta ?? [])) throw new Error(`${at}: word quad placement ${JSON.stringify(meta)}, the golden has ${JSON.stringify(e.quadMeta)}`);
          n += 1;
        }
        if (n === 0) throw new Error(`${c.case}: no caption rasters`);
        drawn += n;
        lines.push(`ok ${c.case} ${n} caption rasters T0`);
      } finally {
        s.free();
      }
    }
  } finally {
    fonts.free();
  }
  return { lines, drawn };
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const { test } = await import("node:test");
  const { default: assert } = await import("node:assert/strict");
  const wasm = await loadMain();

  test("raster_hashes_equal_under_wasm", () => {
    for (const line of rasterHashesEqualUnderWasm(wasm)) console.log(line);
  });

  test("caption_rasters_equal_under_wasm", () => {
    const golden = captionsGolden();
    const { lines, drawn } = captionRastersEqualUnderWasm(wasm, golden);
    for (const line of lines) console.log(line);
    const all = Object.values(golden.rasters).flat();
    assert.equal(drawn, all.length, "every golden raster is drawn");
    assert.ok(drawn >= MIN_CAPTION_RASTERS, `at least ${MIN_CAPTION_RASTERS} caption rasters (${drawn})`);
    for (const item of ["capn", "capm", "capnm"]) {
      assert.ok(all.some((e) => e.item === item && e.width > 0), `the nested and matte caption ${item} is drawn`);
    }
  });
}
