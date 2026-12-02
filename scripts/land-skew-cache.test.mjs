import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CLASSES } from "./build-skew-next.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";
import { CacheFault, cacheOp, cargoConfigs, CLIENT_KEY_FILES, clientKey, clientParts, copyVerified, entryName, gitlinks, jsSurface, KEEP, KEY_FILES, LOCK_FILES, nextParts, parts, pinnedToolchain, problem, prune, readStamp, removeIfBad, restoreOrBuild, skewKey, rustcVersion, store } from "./land-skew-cache.mjs";
import { spawnSync } from "node:child_process";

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
  assert.equal(problem(first.r.clientEntry, clientKey(root, COMMIT, { buildDir: fixtureRoot({}) }), clientParts(COMMIT)), null);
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
  const pin = { pinned: () => "pinned toolchain" };
  const k = clientKey(tree(), COMMIT, pin);
  for (const f of CLIENT_KEY_FILES) assert.notEqual(clientKey(tree({ [f]: "changed" }), COMMIT, pin), k, f);
  assert.equal(clientKey(tree({ "scripts/build-skew-next.mjs": "changed", "crates/fin-core/src/lib.rs": "x" }), COMMIT, pin), k);
  assert.notEqual(clientKey(tree(), COMMIT, { pinned: () => "another toolchain" }), k, "the pinned tree's toolchain");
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
  assert.deepEqual(names, [entryName("client", clientKey(root, COMMIT, { buildDir: fixtureRoot({}) })), entryName("next", skewKey(root), "L1")]);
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
  mkdirSync(join(cacheDir, "next-k-half")); // no stamp, an hour old: garbage
  const longAgo = new Date(Date.UTC(2025, 0, 1));
  utimesSync(join(cacheDir, "next-k-half"), longAgo, longAgo);
  mkdirSync(join(cacheDir, "next-k-fresh")); // no stamp, new: another writer may be removing it; left alone
  mkdirSync(join(cacheDir, "0395e48584d8")); // the old layout
  writeFileSync(join(cacheDir, "0395e48584d8", "stamp.json"), "{}");
  assert.equal(KEEP, 3);
  const removed = prune(cacheDir, { first: (name, st) => name.startsWith("next-k-") && st?.builtFrom === "L1" });
  assert.deepEqual(readdirSync(cacheDir).sort(), ["client-b", "client-c", "client-d", "next-k-L1", "next-k-R2", "next-k-R3", "next-k-fresh"]);
  assert.deepEqual([...removed].sort(), ["0395e48584d8", "client-a", "next-k-R1", "next-k-half"]);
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

test("an entry another check evicts while this one builds the other part changes nothing here (#1047 review 1)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  const target = fixtureRoot({});
  const clientEntry = join(cacheDir, entryName("client", clientKey(root, COMMIT, { buildDir: fixtureRoot({}) })));
  // The client is a hit; the servers one step ahead are refused and rebuilt, and meanwhile another
  // check's prune evicts the client entry this run picked.
  const r = run({ root, cacheDir, target, builtFrom: "L2", tag: "2", accept: () => "the cached additive addon exports differ", buildNext: () => (rmSync(clientEntry, { recursive: true, force: true }), builtNext(target, "2")) });
  assert.equal(r.r.clientHit, true);
  assert.equal(readFileSync(join(target, `skew-client/${COMMIT}/src/packages/preview/dist/f.bin`), "utf8"), `skew-client/${COMMIT}/src/packages/preview/dist 1`);
  assert.equal(readFileSync(join(target, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2");
  assert.deepEqual(readdirSync(target).filter((n) => n.startsWith(".skew-stage")), [], "the staging dir goes");
});

test("a fresh build replaces a refused entry of the same name; a good one another check stored first is kept (#1047 review 3)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  // An entry built from HEAD, refused (its exports differ from this tree's).
  run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "H" });
  const target = fixtureRoot({});
  const fresh = (e) => (readFileSync(join(e, "skew-next/additive/addon/f.bin"), "utf8").endsWith(" 2") ? null : "the cached additive addon exports differ");
  const r = run({ root, cacheDir, target, builtFrom: "H", tag: "2", accept: fresh });
  assert.equal(r.next, 1);
  assert.equal(readFileSync(join(r.r.entry, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2", "the fresh build is stored");
  assert.equal(readFileSync(join(target, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2", "and used");
  // A good entry of the same name (another check's) stays; this run uses it.
  const name = entryName("next", r.r.key, "H");
  const t3 = fixtureRoot({});
  builtNext(t3, "3");
  const kept = store(cacheDir, name, t3, nextParts(), {}, { keep: () => true });
  assert.equal(readFileSync(join(kept, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2");
});

test("the next key follows the dependency pins, the submodules' commits, the toolchain and the build overrides; the client key the toolchain and overrides only (#1047 review 5)", () => {
  const opts = { env: {}, toolchain: () => "rustc 1.99.1", pinned: () => "p" };
  const k = skewKey(tree(), opts);
  const ck = clientKey(tree(), COMMIT, opts);
  for (const f of LOCK_FILES) assert.notEqual(skewKey(tree({ [f]: "changed" }), opts), k, f);
  assert.equal(clientKey(tree({ "Cargo.lock": "changed" }), COMMIT, opts), ck, "the client builds from its pin's own lockfiles");
  assert.notEqual(skewKey(tree(), { ...opts, toolchain: () => "rustc 1.100.0" }), k);
  assert.notEqual(clientKey(tree(), COMMIT, { ...opts, toolchain: () => "rustc 1.100.0" }), ck);
  assert.notEqual(skewKey(tree(), { ...opts, env: { RUSTFLAGS: "-C target-cpu=native" } }), k);
  assert.notEqual(clientKey(tree(), COMMIT, { ...opts, env: { CARGO_PROFILE_RELEASE_LTO: "fat" } }), ck);
  assert.equal(skewKey(tree(), { ...opts, env: { HOME: "/elsewhere" } }), k, "other variables do not count");
  // A submodule's pinned commit (a gitlink) moves the key.
  const repo = tree();
  const git = (...a) => assert.equal(spawnSync("git", a, { cwd: repo, encoding: "utf8" }).status, 0, a.join(" "));
  git("init", "-q");
  git("update-index", "--add", "--cacheinfo", `160000,${"a".repeat(40)},third_party/libvpx`);
  const before = skewKey(repo, opts);
  assert.match(gitlinks(repo), /third_party\/libvpx/);
  git("update-index", "--cacheinfo", `160000,${"b".repeat(40)},third_party/libvpx`);
  assert.notEqual(skewKey(repo, opts), before);
});

test("a fault of the cache's disk is a CacheFault; a store that dies leaves the cache at most one entry over KEEP (#1047 review 6)", () => {
  assert.throws(() => cacheOp("storing x", () => { throw Object.assign(new Error("no space"), { code: "ENOSPC" }); }), (e) => e instanceof CacheFault && /ENOSPC/.test(e.message));
  assert.throws(() => cacheOp("x", () => { throw Object.assign(new Error("perm"), { code: "EACCES" }); }), (e) => e instanceof CacheFault && /EACCES/.test(e.message));
  assert.throws(() => cacheOp("x", () => { throw Object.assign(new Error("other"), { code: "ENOENT" }); }), (e) => !(e instanceof CacheFault));
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  // Each build refused by the next check (another export surface): a new entry every time.
  for (const b of ["A", "B", "C"]) run({ root, cacheDir, target: fixtureRoot({}), builtFrom: b, accept: () => "refused" });
  // The last run dies after its store (its cleanup is killed): it pruned before storing.
  assert.throws(() => run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "D", accept: () => "refused", cleanup: () => { throw new Error("killed"); } }), /killed/);
  const nexts = readdirSync(cacheDir).filter((n) => n.startsWith("next-"));
  assert.ok(nexts.length <= KEEP, `${nexts.length} entries: ${nexts.join(" ")}`);
  assert.ok(nexts.some((n) => n.endsWith("-D")), "the newest build is among them");
});

test("prune makes room for an incoming build only within its own kind and only when it outranks what would go (#1047 review N3)", () => {
  const cacheDir = fixtureRoot({});
  const make = (name, day, stamp = {}) => {
    mkdirSync(join(cacheDir, name));
    writeFileSync(join(cacheDir, name, "stamp.json"), JSON.stringify(stamp));
    const t = new Date(Date.UTC(2026, 0, day));
    utimesSync(join(cacheDir, name, "stamp.json"), t, t);
  };
  ["L1", "L2", "L3"].forEach((b, i) => make(`next-k-${b}`, 1 + i, { builtFrom: b }));
  make("client-c", 1);
  const first = (name, st) => name.startsWith("next-k-") && /^L/.test(st?.builtFrom ?? "");
  // A red batch's build: KEEP landed ones outrank it, so it is not stored and nothing goes.
  const red = prune(cacheDir, { first, incoming: { kind: "next", name: "next-k-R1", first: false } });
  assert.equal(red.admit, false);
  assert.deepEqual(readdirSync(cacheDir).sort(), ["client-c", "next-k-L1", "next-k-L2", "next-k-L3"]);
  // A client build evicts no next entry.
  const client = prune(cacheDir, { first, incoming: { kind: "client", name: "client-d", first: false } });
  assert.equal(client.admit, true);
  assert.deepEqual(readdirSync(cacheDir).sort(), ["client-c", "next-k-L1", "next-k-L2", "next-k-L3"]);
  // A landed build makes the cut: the least recently used landed one goes.
  const landed = prune(cacheDir, { first, incoming: { kind: "next", name: "next-k-L4", first: true } });
  assert.equal(landed.admit, true);
  assert.deepEqual(readdirSync(cacheDir).sort(), ["client-c", "next-k-L2", "next-k-L3"]);
});

test("the compiler cargo selects is keyed: RUSTC, its wrapper, the toolchain rustup resolves (#1047 review 5)", () => {
  const real = rustcVersion(fixtureRoot({}));
  assert.notEqual(rustcVersion(fixtureRoot({}), { ...process.env, RUSTC: "/bin/false" }), real);
  const opts = { env: {}, toolchain: () => "rustc 1.99.1" };
  const k = skewKey(tree(), opts);
  for (const v of ["RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC"]) assert.notEqual(skewKey(tree(), { ...opts, env: { [v]: "/usr/bin/x" } }), k, v);
});

test("a reader (not the merge runner) uses what it finds and writes nothing: no store, no prune, no removal", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const reader = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "P1", write: false });
  assert.deepEqual([reader.r.hit, reader.next, reader.client], [false, 1, 1]);
  assert.equal(existsSync(cacheDir) && readdirSync(cacheDir).length, false, "nothing stored");
  run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  const entry = join(cacheDir, entryName("next", skewKey(root), "L1"));
  writeFileSync(join(entry, "skew-next/additive/addon/f.bin"), "tampered");
  const t = fixtureRoot({});
  const again = run({ root, cacheDir, target: t, builtFrom: "P2", tag: "2", write: false });
  assert.deepEqual([again.r.hit, again.next, again.client], [false, 1, 0], "the bad entry is a miss; the client still hits");
  assert.ok(existsSync(entry), "a reader never removes an entry");
  assert.equal(readFileSync(join(t, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 2");
});

test("copyVerified: a copy that does not match its copied stamp, or an entry gone mid-copy, is a miss, never a hit (#1047 review: no lock)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const { r } = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  const into = () => join(fixtureRoot({}), "copy");
  assert.equal(copyVerified(r.entry, into(), r.key, nextParts()), null);
  writeFileSync(join(r.entry, "skew-next/breaking/addon/f.bin"), "replaced while copying");
  assert.match(copyVerified(r.entry, into(), r.key, nextParts()), /changed since it was stored/);
  assert.match(copyVerified(join(cacheDir, "next-gone"), into(), r.key, nextParts()), /could not be copied whole \(ENOENT\)/);
});

test("the export surface is part of the next key: a landed export change is a new key, not a blocked one (#1047 review N3')", () => {
  const opts = { env: {}, toolchain: () => "rustc", extra: "addon a b\nwasm x" };
  const k = skewKey(tree(), opts);
  assert.notEqual(skewKey(tree(), { ...opts, extra: "addon a b c\nwasm x" }), k);
  assert.equal(skewKey(tree(), { ...opts }), k);
});

test("every cargo config cargo reads is keyed (the tree's by its path in it, CARGO_HOME's), and every CARGO_*/RUST* variable but the noise (#1047 review 5)", () => {
  const home = fixtureRoot({ "config.toml": "[build]\nrustflags = []\n" });
  const opts = (env) => ({ env: { CARGO_HOME: home, ...env }, toolchain: () => "rustc" });
  const k = skewKey(tree(), opts({}));
  writeFileSync(join(home, "config.toml"), '[build]\nrustflags = ["-C", "target-cpu=native"]\n');
  assert.notEqual(skewKey(tree(), opts({})), k, "CARGO_HOME's config");
  const k2 = skewKey(tree(), opts({}));
  assert.notEqual(skewKey(tree({ ".cargo/config.toml": "[build]\n" }), opts({})), k2, "the tree's config");
  assert.match(cargoConfigs(tree({ ".cargo/config.toml": "x" }), { CARGO_HOME: home }), /^\.cargo\/config\.toml /m, "by its path in the tree");
  for (const v of ["CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTFLAGS", "RUSTC_BOOTSTRAP"]) assert.notEqual(skewKey(tree(), opts({ [v]: "x" })), k2, v);
  for (const v of ["CARGO_TARGET_DIR", "CARGO_BUILD_JOBS", "RUST_LOG", "CARGO_TERM_COLOR"]) assert.equal(skewKey(tree(), opts({ [v]: "x" })), k2, v);
});

test("pinnedToolchain reads the pinned commit's own rust-toolchain.toml, not the current tree's", () => {
  const repo = fixtureRoot({ "rust-toolchain.toml": '[toolchain]\nchannel = "1.90.0"\n' });
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...a], { cwd: repo, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-qm", "pin");
  const pin = git("rev-parse", "HEAD").stdout.trim();
  writeFileSync(join(repo, "rust-toolchain.toml"), '[toolchain]\nchannel = "1.99.1"\n');
  const t = pinnedToolchain(repo, pin, { ...process.env, PATH: "" });
  assert.match(t, /^[0-9a-f]{64}\n1\.90\.0\n/, "the pinned commit's channel");
});

test("two writers publishing one name: the second rename fails, the first entry stays whole and serves (#1047 review: no lock)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const t1 = fixtureRoot({});
  builtNext(t1, "1");
  const t2 = fixtureRoot({});
  builtNext(t2, "2");
  const key = skewKey(root);
  const name = entryName("next", key, "H");
  // Writer 2 checks the name (free), and writer 1 publishes before writer 2's rename.
  const e = store(cacheDir, name, t2, nextParts(), { kind: "next", key, builtFrom: "H" }, { hooks: { beforeRename: () => store(cacheDir, name, t1, nextParts(), { kind: "next", key, builtFrom: "H" }) } });
  assert.equal(problem(e, key, nextParts()), null, "the entry there is whole");
  assert.equal(readFileSync(join(e, "skew-next/additive/addon/f.bin"), "utf8"), "skew-next/additive/addon 1", "writer 1's");
  assert.deepEqual(readdirSync(cacheDir).filter((n) => n.startsWith(".tmp-")), [], "writer 2's copy is gone");
});

test("a prune that removes an entry while a reader copies it gives that reader a miss, and it rebuilds (#1047 review: no lock)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const { r } = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  // Half removed (the writer's rmSync got through part of it): the copy no longer matches its stamp.
  rmSync(join(r.entry, "skew-next/breaking"), { recursive: true });
  const t = fixtureRoot({});
  const again = run({ root, cacheDir, target: t, builtFrom: "P", tag: "2", write: false });
  assert.deepEqual([again.r.hit, again.next], [false, 1]);
  assert.equal(readFileSync(join(t, "skew-next/breaking/addon/f.bin"), "utf8"), "skew-next/breaking/addon 2");
  // Removed whole: the same.
  rmSync(r.entry, { recursive: true });
  assert.match(copyVerified(r.entry, join(fixtureRoot({}), "c"), r.key, nextParts()), /could not be copied whole/);
});

test("registry tokens and other credentials are never part of a key (nor hashed)", () => {
  const opts = (env) => ({ env, toolchain: () => "rustc", pinned: () => "p" });
  const k = skewKey(tree(), opts({}));
  for (const v of ["CARGO_REGISTRY_TOKEN", "CARGO_REGISTRIES_CRATES_IO_TOKEN", "CARGO_REGISTRIES_X_CREDENTIAL_PROVIDER", "RUST_SECRET"]) {
    assert.equal(skewKey(tree(), opts({ [v]: "s3cr3t" })), k, v);
    assert.equal(clientKey(tree(), COMMIT, opts({ [v]: "s3cr3t" })), clientKey(tree(), COMMIT, opts({})), v);
  }
});

test("a good entry this run failed to copy (its own disk) is never removed; a bad one is (#1047 round 3, 1)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const { r } = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  assert.equal(removeIfBad(r.entry, r.key, nextParts()), false);
  assert.ok(existsSync(r.entry), "a staging-side failure leaves the landed build alone");
  writeFileSync(join(r.entry, "skew-next/additive/addon/f.bin"), "corrupt");
  assert.equal(removeIfBad(r.entry, r.key, nextParts()), true);
  assert.equal(existsSync(r.entry), false);
});

test("prune skips entries another writer removes while it runs (#1047 round 3, 2)", () => {
  const cacheDir = fixtureRoot({});
  for (const n of ["next-k-a", "next-k-b", "next-k-c", "next-k-d"]) {
    mkdirSync(join(cacheDir, n));
    writeFileSync(join(cacheDir, n, "stamp.json"), "{}");
  }
  // While prune reads the first entry, another writer removes the rest.
  let once = false;
  const first = () => {
    if (!once) for (const n of ["next-k-b", "next-k-c", "next-k-d"]) rmSync(join(cacheDir, n), { recursive: true, force: true });
    once = true;
    return false;
  };
  assert.doesNotThrow(() => prune(cacheDir, { first }));
});

test("a staging dir a killed run left under the target goes after a day (#1047 round 3, 3)", () => {
  const root = tree();
  const target = fixtureRoot({});
  const old = join(target, ".skew-stage-killed");
  mkdirSync(old);
  const longAgo = new Date(Date.UTC(2025, 0, 1));
  utimesSync(old, longAgo, longAgo);
  const fresh = join(target, ".skew-stage-running");
  mkdirSync(fresh);
  run({ root, cacheDir: join(fixtureRoot({}), "skew"), target, builtFrom: "L1" });
  assert.equal(existsSync(old), false);
  assert.ok(existsSync(fresh), "another run's may be in use");
});

test("an entry that holds a link is not used: its text says nothing of what it points at (#1047 round 3, nit)", () => {
  const root = tree();
  const cacheDir = join(fixtureRoot({}), "skew");
  const { r } = run({ root, cacheDir, target: fixtureRoot({}), builtFrom: "L1" });
  rmSync(join(r.entry, "skew-next/additive/addon/f.bin"));
  symlinkSync("/etc/hostname", join(r.entry, "skew-next/additive/addon/f.bin"));
  assert.match(problem(r.entry, r.key, nextParts()), /f\.bin is a link/);
});
