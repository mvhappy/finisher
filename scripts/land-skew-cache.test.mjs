import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CLASSES } from "./build-skew-next.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";
import { jsSurface, KEEP, KEY_FILES, parts, problem, prune, restoreOrBuild, skewKey, store, withLock } from "./land-skew-cache.mjs";

const COMMIT = "c0ffee";
/** A tree with the key's inputs. */
function tree(over = {}) {
  return fixtureRoot({
    "packages/core-types/schema/fin-core.schema.json": JSON.stringify({ "x-minReaderSchema": 14, "x-schemaVersion": 14 }),
    "packages/contracts/src/index.ts": "export const PROTOCOL_VERSION = 2 as const;\n",
    ...Object.fromEntries(KEY_FILES.map((f) => [f, `${f} v1\n`])),
    "crates/fin-core/src/lib.rs": "// any Rust\n",
    ...over,
  });
}
/** What the skew builds leave under a target dir. */
function built(target, tag = "1") {
  for (const p of parts(COMMIT)) {
    if (p.endsWith("built.json")) {
      mkdirSync(join(target, p, ".."), { recursive: true });
      writeFileSync(join(target, p), `{"commit":"${COMMIT}"}`);
    } else {
      mkdirSync(join(target, p), { recursive: true });
      writeFileSync(join(target, p, "f.bin"), `${p} ${tag}`);
    }
  }
  mkdirSync(join(target, "skew-next/additive/target/release"), { recursive: true });
  writeFileSync(join(target, "skew-next/additive/target/release/big"), "build tree");
}

test("the key follows the pins, the schema and protocol versions and the recipe, not the Rust sources", () => {
  const k = skewKey(tree());
  assert.match(k, /^[0-9a-f]{64}$/);
  assert.equal(skewKey(tree({ "crates/fin-core/src/lib.rs": "// changed\n", "crates/fin-node/src/x.rs": "new" })), k, "a Rust change keeps the key");
  for (const f of KEY_FILES) assert.notEqual(skewKey(tree({ [f]: "changed" })), k, f);
  assert.notEqual(skewKey(tree({ "packages/core-types/schema/fin-core.schema.json": JSON.stringify({ "x-minReaderSchema": 14, "x-schemaVersion": 15 }) })), k);
  assert.notEqual(skewKey(tree({ "packages/core-types/schema/fin-core.schema.json": JSON.stringify({ "x-minReaderSchema": 15, "x-schemaVersion": 15 }) })), skewKey(tree({ "packages/core-types/schema/fin-core.schema.json": JSON.stringify({ "x-minReaderSchema": 14, "x-schemaVersion": 15 }) })));
  assert.notEqual(skewKey(tree({ "packages/contracts/src/index.ts": "export const PROTOCOL_VERSION = 3 as const;\n" })), k);
  assert.ok(KEY_FILES.includes("third_party/skew-client.json") && KEY_FILES.includes("scripts/build-skew-next.mjs"));
  assert.throws(() => skewKey(tree({ "packages/contracts/src/index.ts": "nothing" })), /no PROTOCOL_VERSION/);
});

test("a miss builds, stores only what the harness reads, cleans the build up; the next tree with the same key is a hit and builds nothing", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const t1 = fixtureRoot({});
  let builds = 0;
  let cleanups = 0;
  const log = () => {};
  const first = restoreOrBuild({ root, cacheDir, target: t1, commit: COMMIT, build: () => (builds++, built(t1)), cleanup: () => cleanups++, builtFrom: "abc", log });
  assert.deepEqual([first.hit, builds, cleanups], [false, 1, 1]);
  assert.equal(problem(first.entry, first.key, COMMIT), null);
  assert.equal(existsSync(join(first.entry, "skew-next/additive/target")), false, "no build tree in the cache");
  assert.equal(existsSync(join(t1, "skew-next/additive/target")), false, "the target holds the stored parts only");
  assert.equal(JSON.parse(readFileSync(join(first.entry, "stamp.json"), "utf8")).builtFrom, "abc");
  // Another checkout, a Rust change: same key, a hit.
  const t2 = fixtureRoot({});
  const again = restoreOrBuild({ root: tree({ "crates/fin-core/src/lib.rs": "// moved on\n" }), cacheDir, target: t2, commit: COMMIT, build: () => builds++, log });
  assert.deepEqual([again.hit, builds], [true, 1]);
  for (const p of parts(COMMIT)) assert.ok(existsSync(join(t2, p)), p);
  assert.equal(readFileSync(join(t2, "skew-next/breaking/addon/f.bin"), "utf8"), "skew-next/breaking/addon 1");
});

test("an entry is used only when its stamp holds: a changed, missing or extra file, or another key, rebuilds it", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const target = fixtureRoot({});
  const { entry, key } = restoreOrBuild({ root, cacheDir, target, commit: COMMIT, build: () => built(target), log: () => {} });
  const file = join(entry, "skew-next/additive/addon/f.bin");
  writeFileSync(file, "tampered");
  assert.match(problem(entry, key, COMMIT), /f\.bin changed/);
  let builds = 0;
  const t2 = fixtureRoot({});
  const r = restoreOrBuild({ root, cacheDir, target: t2, commit: COMMIT, build: () => (builds++, built(t2, "2")), log: () => {} });
  assert.deepEqual([r.hit, builds], [false, 1]);
  assert.equal(readFileSync(join(r.entry, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2");
  writeFileSync(join(r.entry, "skew-next/additive/addon/extra"), "x");
  assert.match(problem(r.entry, key, COMMIT), /not the ones the stamp lists/);
  rmSync(join(r.entry, "skew-next/additive/addon/extra"));
  rmSync(join(r.entry, "skew-next/breaking/client"), { recursive: true });
  assert.match(problem(r.entry, key, COMMIT), /skew-next\/breaking\/client is missing/);
  assert.match(problem(r.entry, "other", COMMIT), /another key/);
  rmSync(join(r.entry, "stamp.json"));
  assert.match(problem(r.entry, key, COMMIT), /no readable stamp/);
});

test("a build that leaves a part out stores nothing", () => {
  const target = fixtureRoot({});
  const cacheDir = join(fixtureRoot({}), "skew");
  assert.throws(() => store(cacheDir, "k", target, COMMIT), /left no skew-next\/additive\/addon/);
  assert.deepEqual(readdirSync(cacheDir), [], "no entry and no temporary dir left");
});

test("prune keeps the KEEP most recently used entries and the current one", () => {
  const cacheDir = fixtureRoot({});
  const names = ["a", "b", "c", "d", "e"];
  names.forEach((n, i) => {
    mkdirSync(join(cacheDir, n));
    writeFileSync(join(cacheDir, n, "stamp.json"), "{}");
    const t = new Date(Date.UTC(2026, 0, 1 + i));
    utimesSync(join(cacheDir, n, "stamp.json"), t, t);
  });
  mkdirSync(join(cacheDir, "half")); // no stamp: never complete
  assert.equal(KEEP, 3);
  const removed = prune(cacheDir, { current: "a" });
  assert.deepEqual(readdirSync(cacheDir).sort(), ["a", "d", "e"]);
  assert.deepEqual(removed.sort(), ["b", "c", "half"]);
});

test("the key follows every line of crates/ that gates the synthetic step, not the other lines of those files", () => {
  // Named as build-skew-next.mjs names them: only it may spell a skew feature (check-skew-features).
  const [additive, breaking] = CLASSES.map((cls) => `test-skew-${cls}`);
  const gated = (extra) => tree({ "crates/fin-core/src/patch.rs": `fn a() {}\n#[cfg(feature = "${additive}")]\nfn b() {}\n${extra}` });
  const k = skewKey(gated(""));
  assert.equal(skewKey(gated("fn c() {}\n")), k, "an ungated line");
  assert.notEqual(skewKey(gated(`#[cfg(feature = "${breaking}")]\n`)), k, "a new gate");
  assert.notEqual(skewKey(tree({ "crates/fin-core/Cargo.toml": `${additive} = ["x"]\n` })), skewKey(tree({ "crates/fin-core/Cargo.toml": `${additive} = []\n` })));
});

test("jsSurface lists a wasm-bindgen glue file's functions, consts, classes and members", () => {
  const glue = [
    "export function initSync(module) {}",
    "export const VERSION = 1;",
    "export class Session {",
    "    static open(bytes) {}",
    "    get writable() {}",
    "    constructor() {}",
    "    apply(tx) {",
    "        inner(1);",
    "    }",
    "}",
    "function helper() {}",
    "export default __wbg_init;",
  ].join("\n");
  assert.deepEqual(jsSurface(glue), ["Session", "Session.apply", "Session.open", "Session.writable", "VERSION", "initSync"]);
});

test("an entry the caller refuses (not landed, another surface) is rebuilt; a failed build still cleans up and stores nothing", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const t1 = fixtureRoot({});
  restoreOrBuild({ root, cacheDir, target: t1, commit: COMMIT, build: () => built(t1), builtFrom: "rejected", log: () => {} });
  let builds = 0;
  const t2 = fixtureRoot({});
  const lines = [];
  const r = restoreOrBuild({
    root, cacheDir, target: t2, commit: COMMIT, builtFrom: "landed", log: (l) => lines.push(l),
    accept: (_e, stamp) => (stamp.builtFrom === "landed" ? null : "not an ancestor"),
    build: () => (builds++, built(t2, "2")),
  });
  assert.deepEqual([r.hit, builds], [false, 1]);
  assert.match(lines.join("\n"), /is not used \(not an ancestor\)/);
  assert.equal(JSON.parse(readFileSync(join(r.entry, "stamp.json"), "utf8")).builtFrom, "landed");
  // A build that fails: cleanup runs, the entry is gone, nothing half-stored.
  rmSync(cacheDir, { recursive: true });
  let cleaned = 0;
  assert.throws(() => restoreOrBuild({ root, cacheDir, target: fixtureRoot({}), commit: COMMIT, build: () => { throw new Error("cargo failed"); }, cleanup: () => cleaned++, log: () => {} }), /cargo failed/);
  assert.equal(cleaned, 1);
  assert.deepEqual(readdirSync(cacheDir).filter((n) => n !== ".lock"), []);
});

test("withLock: one holder at a time; a dead holder's lock is taken over; a live one is waited for, then refused", () => {
  const dir = fixtureRoot({});
  assert.equal(withLock(dir, () => existsSync(join(dir, ".lock"))), true);
  assert.equal(existsSync(join(dir, ".lock")), false, "released");
  writeFileSync(join(dir, ".lock"), "999999");
  assert.equal(withLock(dir, () => "ran", { alive: () => false }), "ran");
  writeFileSync(join(dir, ".lock"), String(process.pid));
  assert.throws(() => withLock(dir, () => "never", { waitMs: 600, alive: () => true }), /held by pid/);
});
