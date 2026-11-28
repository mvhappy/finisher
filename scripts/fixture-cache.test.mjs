import { test, after } from "node:test";
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { existsSync, mkdirSync, readdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { randomBytes } from "node:crypto";
import { checkDestination, deriveItem, fetchFont, fetchItem, fetchMembers, fontPath, itemPath, main, wav } from "./fixture-cache.mjs";
import { catalogFiles } from "./fixture-fonts.mjs";
import { sha256Hex } from "./archive.mjs";
import { tarGz, zip } from "./archive-fixture.mjs";
import { fixtureRoot, NO_LINKS } from "./gate-helpers.mjs";

// A loopback file server: every fetch in these tests goes to 127.0.0.1, never further.
const files = new Map();
let requests = 0;
const server = createServer((req, res) => {
  requests++;
  const body = files.get(req.url);
  if (!body) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "content-length": body.length }).end(body);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}`;
after(() => server.close());

/** 16-bit PCM WAV, `rate` Hz, `channels`, with sample values from `f(frame, channel)`. */
function pcm16(rate, channels, frames, f) {
  const data = Buffer.alloc(frames * channels * 2);
  for (let i = 0; i < frames; i++) for (let c = 0; c < channels; c++) data.writeInt16LE(f(i, c), (i * channels + c) * 2);
  return wav.encode({ format: 1, channels, rate, bits: 16 }, data);
}

const SRC = pcm16(8000, 2, 8000 * 3, (i, c) => ((i * 7 + c * 1000) % 30000) - 15000); // 3 s stereo
const meta = { licence: "CC-BY-4.0", licenceUrl: "https://example.org/licence", licenceReadAt: "2026-11-18", attribution: "Example" };

function sourceItem(id, body, over = {}) {
  files.set(`/${id}.wav`, body);
  return { id, source: "test", release: "r1", url: `${base}/${id}.wav`, file: `${id}.wav`, sha256: sha256Hex(body), bytes: body.length, ...meta, ...over };
}

function derivedItem(id, from, recipe, body, over = {}) {
  return { id, source: "test", release: "r1", file: `${id}.${recipe.kind === "amiWords" ? "json" : "wav"}`, sha256: sha256Hex(body), bytes: body.length, ...meta, derived: { from, recipe }, ...over };
}

const manifest = (...items) => ({ v: 1, items });
const outside = () => join(fixtureRoot({}), "cache");

test("cache_verifies_hash: a fetched file lands under its SHA-256 prefix; a wrong body is refused and removed", async () => {
  const src = sourceItem("src", SRC);
  const m = manifest(src);
  const cache = outside();
  const root = fixtureRoot({});
  const path = await fetchItem(m, "src", { cacheDir: cache, root });
  assert.equal(path, join(cache, src.sha256.slice(0, 16), "src.wav"));
  assert.deepEqual(readFileSync(path), SRC);
  assert.equal(itemPath(m, "src", { cacheDir: cache }), path);

  // A second fetch finds it by hash and downloads nothing.
  const before = requests;
  await fetchItem(m, "src", { cacheDir: cache, root });
  assert.equal(requests, before);

  // A file in the cache with another hash is deleted, not trusted.
  writeFileSync(path, Buffer.alloc(SRC.length));
  await assert.rejects(fetchItem(m, "src", { cacheDir: cache, root, fetchFn: () => assert.fail("cached") }), /SHA-256 mismatch/);
  assert.equal(existsSync(path), false);
  assert.throws(() => itemPath(m, "src", { cacheDir: cache }), /not in the cache.*fixture-cache\.mjs fetch src/);

  // The server's body is not the pinned one: refused, nothing left behind.
  const bad = { ...src, sha256: sha256Hex(Buffer.from("other")) };
  const cache2 = outside();
  await assert.rejects(fetchItem(manifest(bad), "src", { cacheDir: cache2, root }), /SHA-256 mismatch/);
  assert.equal(existsSync(join(cache2, bad.sha256.slice(0, 16), "src.wav")), false);
  assert.equal(existsSync(join(cache2, bad.sha256.slice(0, 16), "src.wav.part")), false);
  // A derived item is never fetched.
  await assert.rejects(fetchItem(manifest(src, derivedItem("d", "src", { kind: "concat" }, SRC)), "d", { cacheDir: cache2, root }), /derived.*fixture-cache\.mjs derive d/);
});

test("cache_refuses_tracked_destination: inside the work tree only archive/ is allowed", async () => {
  const root = fixtureRoot({ "evals/README.md": "x", "archive/.keep": "" });
  assert.throws(() => checkDestination(join(root, "evals", "cache"), root), /inside the work tree/);
  assert.throws(() => checkDestination(root, root), /inside the work tree/);
  assert.throws(() => checkDestination(join(root, "archived"), root), /inside the work tree/);
  checkDestination(join(root, "archive", "fixtures"), root);
  checkDestination(outside(), root);
  // A link from outside into the tree is followed to where it really writes (where links can be made).
  if (!NO_LINKS) {
    const link = join(fixtureRoot({}), "link");
    symlinkSync(join(root, "evals"), link);
    assert.throws(() => checkDestination(join(link, "cache"), root), /inside the work tree/);
  }
  // fetch and derive refuse before anything is written.
  const m = manifest(sourceItem("src", SRC));
  await assert.rejects(fetchItem(m, "src", { cacheDir: join(root, "evals", "cache"), root }), /inside the work tree/);
  assert.equal(existsSync(join(root, "evals", "cache")), false);
});

test("derive_is_reproducible: a segment cut gives the same pinned bytes in two fresh caches", async () => {
  const src = sourceItem("src", SRC);
  // 0.5 s .. 1.25 s of 8 kHz stereo: frames 4000 .. 10000, cut on whole frames.
  const want = wav.encode({ format: 1, channels: 2, rate: 8000, bits: 16 }, wav.decode(SRC).data.subarray(4000 * 4, 10000 * 4));
  const cut = derivedItem("cut", "src", { kind: "segment", method: "wav" }, want, { segment: { startUs: 500_000, endUs: 1_250_000 } });
  const m = manifest(src, cut);
  const root = fixtureRoot({});
  const [a, b] = [outside(), outside()];
  const pa = await deriveItem(m, "cut", { cacheDir: a, root });
  const pb = await deriveItem(m, "cut", { cacheDir: b, root });
  assert.deepEqual(readFileSync(pa), want);
  assert.deepEqual(readFileSync(pb), want);
  assert.equal(pa, join(a, cut.sha256.slice(0, 16), "cut.wav"));
  // The source was fetched on the way; a recipe whose output is not the pin is refused and
  // names what it got, so a new item can be pinned from the message.
  assert.ok(existsSync(join(a, src.sha256.slice(0, 16), "src.wav")));
  const off = { ...cut, segment: { startUs: 500_000, endUs: 1_000_000 } };
  await assert.rejects(deriveItem(manifest(src, off), "cut", { cacheDir: outside(), root }), /SHA-256 mismatch .*got [0-9a-f]{64}, \d+ bytes/);
});

test("concat joins WAV utterances in order; mismatched formats are refused", async () => {
  const u1 = sourceItem("u1", pcm16(16000, 1, 1600, (i) => i));
  const u2 = sourceItem("u2", pcm16(16000, 1, 800, (i) => -i));
  const joined = wav.encode({ format: 1, channels: 1, rate: 16000, bits: 16 }, Buffer.concat([wav.decode(files.get("/u1.wav")).data, wav.decode(files.get("/u2.wav")).data]));
  const both = derivedItem("both", ["u1", "u2"], { kind: "concat" }, joined);
  const root = fixtureRoot({});
  assert.deepEqual(readFileSync(await deriveItem(manifest(u1, u2, both), "both", { cacheDir: outside(), root })), joined);
  const u3 = sourceItem("u3", pcm16(8000, 1, 800, (i) => i));
  const mixed = derivedItem("mixed", ["u1", "u3"], { kind: "concat" }, joined);
  await assert.rejects(deriveItem(manifest(u1, u3, mixed), "mixed", { cacheDir: outside(), root }), /format differs/);
});

test("amiWords turns AMI words XML into a word table, punctuation dropped, fillers marked", async () => {
  const xml = (who, rows) =>
    Buffer.from(`<?xml version="1.0" encoding="ISO-8859-1"?>\n<nite:root nite:id="ES2002a.${who}.words" xmlns:nite="http://nite.sourceforge.net/">\n${rows}\n</nite:root>\n`);
  const a = sourceItem("wa", xml("A", `<w nite:id="ES2002a.A.words0" starttime="0.10" endtime="0.42">Um</w>\n<w nite:id="ES2002a.A.words1" starttime="0.42" endtime="0.9">we&apos;re</w>\n<w nite:id="ES2002a.A.words2" starttime="0.9" endtime="0.9" punc="true">.</w>\n<vocalsound nite:id="x" starttime="1" endtime="2" type="laugh"/>`));
  const b = sourceItem("wb", xml("B", `<w nite:id="ES2002a.B.words0" starttime="0.20" endtime="0.5">okay</w>`));
  const table = [
    { asset: "meeting.wav", id: "ES2002a.A.words0", startUs: 100000, endUs: 420000, text: "Um", filler: true, speaker: "A" },
    { asset: "meeting.wav", id: "ES2002a.B.words0", startUs: 200000, endUs: 500000, text: "okay", speaker: "B" },
    { asset: "meeting.wav", id: "ES2002a.A.words1", startUs: 420000, endUs: 900000, text: "we're", speaker: "A" },
  ];
  const body = Buffer.from(`${JSON.stringify(table)}\n`);
  const recipe = { kind: "amiWords", asset: "meeting.wav", speakers: { wa: "A", wb: "B" }, fillers: ["um", "uh"] };
  const words = derivedItem("words", ["wa", "wb"], recipe, body);
  const root = fixtureRoot({});
  const p1 = await deriveItem(manifest(a, b, words), "words", { cacheDir: outside(), root });
  assert.deepEqual(JSON.parse(readFileSync(p1, "utf8")), table);
});

test("the CLI: path prints the cached file; fetch needs a cache; a tracked cache is refused", async () => {
  const root = fixtureRoot({});
  const src = sourceItem("src", SRC);
  mkdirSync(join(root, "evals"), { recursive: true });
  writeFileSync(join(root, "evals", "fixtures.json"), JSON.stringify(manifest(src)));
  const out = [];
  const io = { log: (s) => out.push(s), error: (s) => out.push(s) };
  assert.equal(await main(["fetch", "src", "--root", root], {}, io), 1);
  assert.match(out.pop(), /FIN_MEDIA_FIXTURES is not set/);
  const cache = outside();
  assert.equal(await main(["fetch", "src", "--root", root], { FIN_MEDIA_FIXTURES: cache }, io), 0);
  assert.equal(out.pop(), join(cache, src.sha256.slice(0, 16), "src.wav"));
  assert.equal(await main(["path", "src", "--root", root, "--cache", cache], {}, io), 0);
  assert.equal(out.pop(), join(cache, src.sha256.slice(0, 16), "src.wav"));
  assert.equal(await main(["path", "nope", "--root", root, "--cache", cache], {}, io), 1);
  assert.match(out.pop(), /no item nope/);
  assert.equal(await main(["fetch", "src", "--root", root, "--cache", join(root, "cache")], {}, io), 1);
  assert.match(out.pop(), /inside the work tree/);
  assert.equal(await main(["frob"], {}, io), 2);
});

test("cache_refuses_link_into_tracked_tree: a link inside an outside cache is not followed into the work tree", { skip: NO_LINKS }, async () => {
  const src = sourceItem("src", SRC);
  const derived = derivedItem("cut", "src", { kind: "concat" }, wav.encode({ format: 1, channels: 2, rate: 8000, bits: 16 }, wav.decode(SRC).data));
  const m = manifest(src, derived);
  const prefix = (it) => it.sha256.slice(0, 16);
  for (const [id, it] of [["src", src], ["cut", derived]]) {
    const root = fixtureRoot({ "evals/tracked/keep.txt": "tracked" });
    const cache = outside();
    mkdirSync(cache, { recursive: true });
    // `<cache>/<sha16>` is a link to a tracked folder.
    symlinkSync(join(root, "evals", "tracked"), join(cache, prefix(it)));
    for (const run of [fetchItem, deriveItem]) {
      if (run === fetchItem && id === "cut") continue;
      await assert.rejects(run(m, id, { cacheDir: cache, root }), /link/);
    }
    assert.deepEqual(readdirSync(join(root, "evals", "tracked")), ["keep.txt"]);
  }
});

test("cache_refuses_link_destination: a link in place of the cached file is refused, its target untouched", { skip: NO_LINKS }, async () => {
  const src = sourceItem("src", SRC);
  const derived = derivedItem("cut", "src", { kind: "concat" }, SRC);
  const m = manifest(src, derived);
  const root = fixtureRoot({ "evals/tracked/target.wav": "tracked" });
  const cache = outside();
  for (const it of [src, derived]) {
    mkdirSync(join(cache, it.sha256.slice(0, 16)), { recursive: true });
    symlinkSync(join(root, "evals", "tracked", "target.wav"), join(cache, it.sha256.slice(0, 16), it.file));
  }
  await assert.rejects(fetchItem(m, "src", { cacheDir: cache, root }), /link/);
  await assert.rejects(deriveItem(m, "cut", { cacheDir: cache, root }), /link/);
  assert.equal(readFileSync(join(root, "evals", "tracked", "target.wav"), "utf8"), "tracked");
  assert.deepEqual(readdirSync(join(root, "evals", "tracked")), ["target.wav"]);
});

/** An item that is one member of the archive served at `/<name>`. */
function memberItem(id, name, path, body, within, over = {}) {
  return { id, source: "test", release: "r1", url: `${base}/${name}`, member: { path, within }, file: path.split("/").pop(), sha256: sha256Hex(body), bytes: body.length, ...meta, ...over };
}

test("member_streams_from_archive: listed members of a .tar.gz come from one read, which stops after the last", async () => {
  const a = Buffer.from("alpha\n");
  const b = Buffer.from("bravo bravo\n");
  // Incompressible padding after the members: a read that went on would fetch all of it.
  const tgz = tarGz([{ name: "c/a.txt", data: a }, { name: "c/b.txt", data: b }, { name: "c/pad.bin", data: randomBytes(4_000_000) }]);
  files.set("/c.tar.gz", tgz);
  const ma = memberItem("ma", "c.tar.gz", "c/a.txt", a, tgz.length);
  const mb = memberItem("mb", "c.tar.gz", "c/b.txt", b, tgz.length);
  const m = manifest(ma, mb);
  const root = fixtureRoot({});
  const cache = outside();
  const before = requests;
  let read = 0;
  const counting = async (url, init) => {
    const res = await fetch(url, init);
    const reader = res.body.getReader();
    const body = new ReadableStream({ async pull(c) { const { done, value } = await reader.read(); if (done) c.close(); else { read += value.length; c.enqueue(value); } }, cancel: () => reader.cancel() });
    return new Response(body, { status: res.status });
  };
  const paths = await fetchMembers(m, ["ma", "mb"], { cacheDir: cache, root, fetchFn: counting });
  assert.equal(requests, before + 1, "one request for both members");
  assert.ok(read < tgz.length / 2, `read ${read} of ${tgz.length} bytes`);
  assert.deepEqual(paths.map((p) => readFileSync(p)), [a, b]);
  assert.equal(itemPath(m, "mb", { cacheDir: cache }), join(cache, mb.sha256.slice(0, 16), "b.txt"));
  // Cached: nothing is read again, by fetchItem either.
  await fetchItem(m, "ma", { cacheDir: cache, root, fetchFn: () => assert.fail("cached") });
});

test("member_fails_closed: a wrong hash, a missing member and a read past `within` write nothing", async () => {
  const a = Buffer.from("alpha\n");
  const tgz = tarGz([{ name: "pad.bin", data: randomBytes(100_000) }, { name: "c/a.txt", data: a }]);
  files.set("/d.tar.gz", tgz);
  const root = fixtureRoot({});
  const cases = [
    [memberItem("ma", "d.tar.gz", "c/a.txt", Buffer.from("ALPHA\n"), tgz.length), /SHA-256 mismatch/],
    [memberItem("ma", "d.tar.gz", "c/a.txt", Buffer.from("alp"), tgz.length), /more than the pinned 3 bytes/],
    [memberItem("ma", "d.tar.gz", "c/none.txt", a, tgz.length), /missing/],
    [memberItem("ma", "d.tar.gz", "c/a.txt", a, 20_000), /more than .*20000/],
  ];
  for (const [it, err] of cases) {
    const cache = outside();
    await assert.rejects(fetchItem(manifest(it), "ma", { cacheDir: cache, root }), err);
    assert.equal(existsSync(join(cache, it.sha256.slice(0, 16), it.file)), false);
    assert.deepEqual(existsSync(cache) ? readdirSync(cache).filter((d) => d.startsWith(".stage")) : [], []);
  }
});

test("member_from_zip: a zip is downloaded whole (bounded by `within`) and only the listed member kept", async () => {
  const x = Buffer.from("<w>words</w>\n");
  const z = zip([{ name: "w/x.xml", data: x }, { name: "w/y.xml", data: "other" }]);
  files.set("/e.zip", z);
  const root = fixtureRoot({});
  const cache = outside();
  const it = memberItem("mx", "e.zip", "w/x.xml", x, z.length);
  assert.deepEqual(readFileSync(await fetchItem(manifest(it), "mx", { cacheDir: cache, root })), x);
  assert.deepEqual(readdirSync(join(cache, it.sha256.slice(0, 16))), ["x.xml"]);
  await assert.rejects(fetchItem(manifest({ ...it, member: { path: "w/x.xml", within: z.length - 1 } }), "mx", { cacheDir: outside(), root }), /more than/);
});

test("member_own_within: in a shared read each member is held to its own within, not the group's largest", async () => {
  const a = Buffer.from("early\n");
  const b = Buffer.from("late\n");
  const tgz = tarGz([{ name: "g/a.txt", data: a }, { name: "g/pad.bin", data: randomBytes(1_000_000) }, { name: "g/b.txt", data: b }]);
  files.set("/g.tar.gz", tgz);
  const root = fixtureRoot({});
  // b sits after 1 MB: a within of 20 kB for it fails (the read may run 256 KiB ahead of a
  // member's end), though a's within covers the archive.
  const m = manifest(memberItem("ga", "g.tar.gz", "g/a.txt", a, tgz.length), memberItem("gb", "g.tar.gz", "g/b.txt", b, 20_000));
  await assert.rejects(fetchMembers(m, ["ga", "gb"], { cacheDir: outside(), root }), /gb: .*within \(20000 bytes\)/);
  // a early with a small within, b late with a large one: fine.
  const ok = manifest(memberItem("ga", "g.tar.gz", "g/a.txt", a, 20_000), memberItem("gb", "g.tar.gz", "g/b.txt", b, tgz.length));
  const paths = await fetchMembers(ok, ["ga", "gb"], { cacheDir: outside(), root });
  assert.deepEqual(paths.map((p) => readFileSync(p)), [a, b]);
  // A zip is read whole, so every member's within must cover the whole download.
  const z = zip([{ name: "w/x.xml", data: "x" }, { name: "w/y.xml", data: "y" }]);
  files.set("/h.zip", z);
  const zm = manifest(memberItem("zx", "h.zip", "w/x.xml", Buffer.from("x"), z.length), memberItem("zy", "h.zip", "w/y.xml", Buffer.from("y"), z.length - 1));
  await assert.rejects(fetchMembers(zm, ["zx", "zy"], { cacheDir: outside(), root }), /zy: .*within/);
});

/** A font catalog shaped like `crates/fin-fonts/catalog/catalog.json`, its files served on loopback. */
function fontCatalog(styles) {
  return {
    catalogVersion: "2026.11.1",
    fallback: [],
    entries: [{ id: "sans", family: "Sans", licence: { spdx: "OFL-1.1", url: "https://example.org/ofl" }, homepage: "https://example.org", scripts: ["Latn"], styles }],
  };
}
const fontStyle = (id, body, urls) => ({ id, weight: id === "bold" ? 700 : 400, italic: false, file: { sha256: sha256Hex(body), size: body.length, format: "ttf", faces: [] }, sources: urls.map((url) => ({ url })) });

test("font_fetch_pins_by_catalog: an entry's files land in <cache>/fonts/<sha256>, tried source by source, each hash-checked", async () => {
  const regular = randomBytes(3000);
  const bold = randomBytes(2000);
  files.set("/sans-regular.ttf", regular);
  files.set("/sans-bold.ttf", bold);
  files.set("/sans-bold-wrong.ttf", randomBytes(2000));
  // The regular file is served twice (a variable font serving two styles is one file); the bold's first source is gone.
  const catalog = fontCatalog([fontStyle("regular", regular, [`${base}/sans-regular.ttf`]), fontStyle("bold", bold, [`${base}/gone.ttf`, `${base}/sans-bold.ttf`]), fontStyle("medium", regular, [`${base}/sans-regular.ttf`])]);
  assert.deepEqual(catalogFiles(catalog, "sans").map((f) => f.sha256), [sha256Hex(regular), sha256Hex(bold)]);
  assert.throws(() => catalogFiles(catalog, "serif"), /no font catalog entry serif/);
  const cacheDir = outside();
  const got = await fetchFont("sans", { cacheDir, root: fixtureRoot({}), catalog });
  assert.deepEqual(got, [fontPath(cacheDir, sha256Hex(regular)), fontPath(cacheDir, sha256Hex(bold))]);
  assert.equal(got[0], join(cacheDir, "fonts", sha256Hex(regular)));
  assert.deepEqual(readFileSync(got[0]), regular);
  assert.deepEqual(readFileSync(got[1]), bold);
  // Cached: verified, not fetched again.
  const before = requests;
  await fetchFont("sans", { cacheDir, root: fixtureRoot({}), catalog });
  assert.equal(requests, before);
  // A cached file with other bytes is deleted and downloaded again, not refused.
  writeFileSync(got[1], Buffer.alloc(bold.length, 0x41));
  const again = await fetchFont("sans", { cacheDir, root: fixtureRoot({}), catalog });
  assert.deepEqual(again, got);
  assert.deepEqual(readFileSync(got[1]), bold);
  // Every source serves other bytes: refused, nothing kept.
  const wrong = fontCatalog([fontStyle("bold", bold, [`${base}/sans-bold-wrong.ttf`])]);
  const fresh = outside();
  await assert.rejects(fetchFont("sans", { cacheDir: fresh, root: fixtureRoot({}), catalog: wrong }), /SHA-256 mismatch/);
  assert.equal(existsSync(fontPath(fresh, sha256Hex(bold))), false);
  // A cache in the work tree outside archive/ is refused, as for every fixture.
  const root = fixtureRoot({});
  await assert.rejects(fetchFont("sans", { cacheDir: join(root, "media"), root, catalog }), /inside the work tree/);
});
