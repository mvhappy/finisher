import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CLASSES } from "./build-skew-next.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";
import { CLIENT_KEY_FILES, clientKey, clientParts, entryName, jsSurface, KEEP, KEY_FILES, nextParts, parts, problem, prune, readStamp, restoreOrBuild, skewKey, store, withLock } from "./land-skew-cache.mjs";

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
/** What the builds leave under a target dir: `list`'s parts and a build tree the cache must not take. */
function leave(target, list, tag) {
  for (const p of list) {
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
const builtNext = (target, tag = "1") => leave(target, nextParts(), tag);
const builtClient = (target, tag = "1") => leave(target, clientParts(COMMIT), tag);
/** A restoreOrBuild call counting its builds: `{ r, client, next }`. */
function run(o) {
  const n = { client: 0, next: 0 };
  const r = restoreOrBuild({
    commit: COMMIT, log: () => {},
    buildClient: () => (n.client++, builtClient(o.target, o.tag)),
    buildNext: () => (n.next++, o.failNext ? (() => { throw new Error(o.failNext); })() : builtNext(o.target, o.tag)),
    ...o,
  });
  return { r, ...n };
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

test("a miss builds both, stores only what the harness reads, cleans the build up; the next tree with the same key builds nothing", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const t1 = fixtureRoot({});
  let cleanups = 0;
  const first = run({ root, cacheDir, target: t1, builtFrom: "abc", cleanup: () => cleanups++ });
  assert.deepEqual([first.r.hit, first.client, first.next, cleanups], [false, 1, 1, 1]);
  assert.equal(problem(first.r.entry, first.r.key, nextParts()), null);
  assert.equal(problem(first.r.clientEntry, clientKey(root), clientParts(COMMIT)), null);
  assert.equal(existsSync(join(first.r.entry, "skew-next/additive/target")), false, "no build tree in the cache");
  assert.equal(existsSync(join(t1, "skew-next/additive/target")), false, "the target holds the stored parts only");
  assert.equal(readStamp(first.r.entry).builtFrom, "abc");
  // Another checkout, a Rust change: same keys, a hit for both.
  const t2 = fixtureRoot({});
  const again = run({ root: tree({ "crates/fin-core/src/lib.rs": "// moved on\n" }), cacheDir, target: t2, builtFrom: "def" });
  assert.deepEqual([again.r.hit, again.r.clientHit, again.client, again.next], [true, true, 0, 0]);
  for (const p of parts(COMMIT)) assert.ok(existsSync(join(t2, p)), p);
  assert.equal(readFileSync(join(t2, "skew-next/breaking/addon/f.bin"), "utf8"), "skew-next/breaking/addon 1");
});

test("the pinned client's key follows its pin and recipe only; a next-step rebuild keeps the cached client", () => {
  const k = clientKey(tree());
  for (const f of CLIENT_KEY_FILES) assert.notEqual(clientKey(tree({ [f]: "changed" })), k, f);
  assert.equal(clientKey(tree({ "scripts/build-skew-next.mjs": "changed", "crates/fin-core/src/lib.rs": "x" })), k);
  // The servers one step ahead are refused (another export surface): only they are rebuilt.
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  const t2 = fixtureRoot({});
  const r = run({ root, cacheDir, target: t2, builtFrom: "L2", tag: "2", accept: () => "the cached additive addon exports differ" });
  assert.deepEqual([r.client, r.next, r.r.clientHit], [0, 1, true]);
  assert.equal(readFileSync(join(t2, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2");
  assert.equal(readFileSync(join(t2, `skew-client/${COMMIT}/src/packages/preview/dist/f.bin`), "utf8"), `skew-client/${COMMIT}/src/packages/preview/dist 1`);
});

test("a red batch's build never takes the place of the landed one: the next check after it hits the landed build", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  // Landed L1; then a batch whose tree the L1 build does not serve (new exports) builds R1 and is rejected.
  run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  const red = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "R1", tag: "2", accept: (_e, st) => (st.builtFrom === "L1" ? "the cached additive addon exports differ" : null) });
  assert.equal(red.next, 1);
  assert.ok(existsSync(join(cacheDir, entryName("next", red.r.key, "L1"))), "L1 is still there");
  // The next check is on the landed line: R1 is no ancestor, L1 serves.
  const landed = (st) => st.builtFrom === "L1";
  const t3 = fixtureRoot({});
  const lines = [];
  const after = run({ root, cacheDir, target: t3, builtFrom: "L2", log: (l) => lines.push(l), accept: (_e, st) => (landed(st) ? null : "it was built from R1, which is not an ancestor of HEAD"), landed });
  assert.deepEqual([after.r.hit, after.next, after.client], [true, 0, 0]);
  assert.equal(readFileSync(join(t3, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 1");
  assert.match(lines.join("\n"), /not an ancestor/);
});

test("a check killed in its build (exit 75, a failed cargo) leaves the landed build in place and stores nothing", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  let cleaned = 0;
  assert.throws(() => run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "B2", accept: () => "the cached additive addon exports differ", failNext: "disk below the floor (exit 75)", cleanup: () => cleaned++ }), /exit 75/);
  assert.equal(cleaned, 1);
  const names = readdirSync(cacheDir).filter((n) => n !== ".lock").sort();
  assert.deepEqual(names, [entryName("client", clientKey(root)), entryName("next", skewKey(root), "L1")]);
  const next = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L3" });
  assert.deepEqual([next.r.hit, next.next, next.client], [true, 0, 0]);
});

test("an entry whose files no longer match its stamp is removed and rebuilt; another key is not used", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const { r } = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  writeFileSync(join(r.entry, "skew-next/additive/addon/f.bin"), "tampered");
  assert.match(problem(r.entry, r.key, nextParts()), /f\.bin changed/);
  const t2 = fixtureRoot({});
  const again = run({ root, cacheDir, target: t2, builtFrom: "L1", tag: "2" });
  assert.deepEqual([again.r.hit, again.next, again.client], [false, 1, 0]);
  assert.equal(readFileSync(join(again.r.entry, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2");
  writeFileSync(join(again.r.entry, "skew-next/additive/addon/extra"), "x");
  assert.match(problem(again.r.entry, again.r.key, nextParts()), /not the ones the stamp lists/);
  rmSync(join(again.r.entry, "skew-next/additive/addon/extra"));
  rmSync(join(again.r.entry, "skew-next/breaking/client"), { recursive: true });
  assert.match(problem(again.r.entry, again.r.key, nextParts()), /skew-next\/breaking\/client is missing/);
  assert.match(problem(again.r.entry, "other", nextParts()), /another key/);
  rmSync(join(again.r.entry, "stamp.json"));
  assert.match(problem(again.r.entry, again.r.key, nextParts()), /no readable stamp/);
});

test("a build that leaves a part out stores nothing", () => {
  const target = fixtureRoot({});
  const cacheDir = join(fixtureRoot({}), "skew");
  assert.throws(() => store(cacheDir, entryName("next", "k", "x"), target, nextParts()), /left no skew-next\/additive\/addon/);
  assert.deepEqual(readdirSync(cacheDir), [], "no entry and no temporary dir left");
});

test("prune keeps KEEP entries of each kind, the current key's landed builds first, then the most recently used", () => {
  const cacheDir = fixtureRoot({});
  const make = (name, day, stamp = {}) => {
    mkdirSync(join(cacheDir, name));
    writeFileSync(join(cacheDir, name, "stamp.json"), JSON.stringify(stamp));
    const t = new Date(Date.UTC(2026, 0, day));
    utimesSync(join(cacheDir, name, "stamp.json"), t, t);
  };
  make("next-k-L1", 1, { builtFrom: "L1" });
  ["R1", "R2", "R3"].forEach((b, i) => make(`next-k-${b}`, 2 + i, { builtFrom: b }));
  ["a", "b", "c", "d"].forEach((c, i) => make(`client-${c}`, 1 + i));
  mkdirSync(join(cacheDir, "next-k-half")); // no stamp: never complete
  mkdirSync(join(cacheDir, "0395e48584d8")); // the old layout
  writeFileSync(join(cacheDir, "0395e48584d8", "stamp.json"), "{}");
  assert.equal(KEEP, 3);
  const removed = prune(cacheDir, { first: (name, st) => name.startsWith("next-k-") && st?.builtFrom === "L1" });
  assert.deepEqual(readdirSync(cacheDir).sort(), ["client-b", "client-c", "client-d", "next-k-L1", "next-k-R2", "next-k-R3"]);
  assert.deepEqual(removed.sort(), ["0395e48584d8", "client-a", "next-k-R1", "next-k-half"]);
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

test("withLock: one holder at a time; a dead holder's lock is taken over; a live one is waited for, then refused", () => {
  const dir = fixtureRoot({});
  assert.equal(withLock(dir, () => existsSync(join(dir, ".lock"))), true);
  assert.equal(existsSync(join(dir, ".lock")), false, "released");
  writeFileSync(join(dir, ".lock"), "999999");
  assert.equal(withLock(dir, () => "ran", { alive: () => false }), "ran");
  writeFileSync(join(dir, ".lock"), String(process.pid));
  assert.throws(() => withLock(dir, () => "never", { waitMs: 600, alive: () => true }), /held by pid/);
});
