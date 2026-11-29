import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { createReadStream } from "node:fs";
import { join } from "node:path";
import { gunzipSync, gzipSync } from "node:zlib";
import { randomBytes } from "node:crypto";
import { Readable } from "node:stream";
import { extractTarGz, extractZip, fetchBounded, fetchPinned, scanTarGz } from "./archive.mjs";
import { sha, tarGz, zip } from "./archive-fixture.mjs";
import { fixtureRoot, NO_LINKS } from "./gate-helpers.mjs";

const body = Buffer.from("x".repeat(1000));
const respond = (chunks) => async () => new Response(new ReadableStream({ start(c) { for (const k of chunks) c.enqueue(k); c.close(); } }));

test("fetchPinned refuses a body longer than the pinned bytes, aborting at the cap, and leaves no .part", async () => {
  const dest = join(fixtureRoot({}), "a.bin");
  let pulled = 0;
  const fetchFn = async () => new Response(new ReadableStream({ pull(c) { pulled++; c.enqueue(body); if (pulled > 50) c.close(); } }));
  await assert.rejects(fetchPinned("https://x/a", dest, sha(body), { fetchFn, bytes: body.length }), /more than the pinned 1000 bytes/);
  assert.ok(pulled < 50, `stopped reading at the cap (${pulled} chunks)`);
  assert.equal(existsSync(`${dest}.part`), false);
  assert.equal(existsSync(dest), false);
});

test("fetchPinned refuses a short body and removes the .part; a matching body lands", async () => {
  const dest = join(fixtureRoot({}), "a.bin");
  await assert.rejects(fetchPinned("https://x/a", dest, sha(body), { fetchFn: respond([body.subarray(0, 10)]), bytes: body.length }), /10 bytes, the pin says 1000/);
  assert.equal(existsSync(`${dest}.part`), false);
  await fetchPinned("https://x/a", dest, sha(body), { fetchFn: respond([body.subarray(0, 600), body.subarray(600)]), bytes: body.length });
  assert.deepEqual(readFileSync(dest), body);
});

test("fetchPinned removes the .part when the stream breaks", async () => {
  const dest = join(fixtureRoot({}), "a.bin");
  const fetchFn = async () => new Response(new ReadableStream({ start(c) { c.enqueue(body.subarray(0, 100)); c.error(new Error("connection reset")); } }));
  await assert.rejects(fetchPinned("https://x/a", dest, sha(body), { fetchFn, bytes: body.length }), /connection reset/);
  assert.equal(existsSync(`${dest}.part`), false);
});

test("a symlink at a destination is replaced, never followed", { skip: NO_LINKS }, async () => {
  const root = fixtureRoot({});
  const victim = join(root, "victim.txt");
  writeFileSync(victim, "keep");
  mkdirSync(join(root, "out"));
  const dest = join(root, "out", "m.txt");
  symlinkSync(victim, dest);
  const archive = join(root, "a.tgz");
  writeFileSync(archive, tarGz([{ name: "m.txt", data: "member" }]));
  await extractTarGz(createReadStream(archive), { "m.txt": { dest, sha256: sha("member") } });
  assert.equal(readFileSync(victim, "utf8"), "keep");
  assert.equal(readFileSync(dest, "utf8"), "member");
  // The .part of a download is not followed either.
  const target = join(root, "t.bin");
  writeFileSync(target, "keep");
  symlinkSync(target, join(root, "d.bin.part"));
  await fetchPinned("https://x/d", join(root, "d.bin"), sha(body), { fetchFn: respond([body]), bytes: body.length });
  assert.equal(readFileSync(target, "utf8"), "keep");
});

test("scanTarGz visits every regular member and hands over at most the bytes asked for", async () => {
  const root = fixtureRoot({});
  const file = join(root, "a.tar.gz");
  const long = `${"d/".repeat(60)}long.txt`;
  writeFileSync(file, tarGz([
    { name: "a/one.txt", data: "first file" },
    { name: "a/link", type: "2" },
    { name: long, data: "long name" },
    { name: "a/two.bin", data: Buffer.alloc(3000, 7) },
  ]));
  const seen = [];
  await scanTarGz(createReadStream(file), (name, size) => {
    seen.push([name, size]);
    return name.endsWith(".bin") ? 4 : name.endsWith(".txt") ? Infinity : 0;
  }, (name, body) => seen.push([name, body.toString("hex")]));
  assert.deepEqual(seen, [
    ["a/one.txt", 10],
    ["a/one.txt", Buffer.from("first file").toString("hex")],
    [long, 9],
    [long, Buffer.from("long name").toString("hex")],
    ["a/two.bin", 3000],
    ["a/two.bin", "07070707"],
  ]);
});

test("scanTarGz stops where want returns a negative number, and refuses an archive cut short", async () => {
  const root = fixtureRoot({});
  const file = join(root, "a.tar.gz");
  writeFileSync(file, tarGz([{ name: "a/1.txt", data: "one" }, { name: "b/2.txt", data: "two" }, { name: "c/3.txt", data: "three" }]));
  const seen = [];
  await scanTarGz(createReadStream(file), (name) => (name.startsWith("c/") ? -1 : (seen.push(name), 0)), () => {});
  assert.deepEqual(seen, ["a/1.txt", "b/2.txt"]);
  const raw = gunzipSync(readFileSync(file));
  writeFileSync(file, gzipSync(raw.subarray(0, 512 + 100)));
  await assert.rejects(scanTarGz(createReadStream(file), () => Infinity, () => {}), /cut short/);
});

test("an oversized member is refused while it unpacks: tar.gz stops reading past its pinned bytes, zip inflates no more", async () => {
  const big = Buffer.alloc(8 * 1024 * 1024); // compresses to a few kB: a bomb in miniature
  const dir = fixtureRoot({});
  // Incompressible, so how far the read went shows in the compressed bytes fed.
  const tgz = tarGz([{ name: "m/big.bin", data: randomBytes(2 * 1024 * 1024) }, { name: "m/after.bin", data: "x" }]);
  let fed = 0;
  async function* chunks() {
    for (let at = 0; at < tgz.length; at += 1024) {
      fed += 1024;
      yield tgz.subarray(at, at + 1024);
    }
  }
  const want = { "m/big.bin": { dest: join(dir, "big.bin"), bytes: 4096 } };
  await assert.rejects(extractTarGz(Readable.from(chunks(), { highWaterMark: 1 }), want), /m\/big\.bin: more than the pinned 4096 bytes/);
  assert.equal(existsSync(join(dir, "big.bin")), false);
  assert.ok(fed < tgz.length / 10, `stopped reading (${fed} of ${tgz.length} bytes)`);
  // At its pinned size it unpacks.
  await extractTarGz(Readable.from([tarGz([{ name: "m/ok.bin", data: "12345" }])]), { "m/ok.bin": { dest: join(dir, "ok.bin"), bytes: 5 } });
  assert.equal(readFileSync(join(dir, "ok.bin"), "utf8"), "12345");

  const zfile = join(dir, "a.zip");
  writeFileSync(zfile, zip([{ name: "w/big.bin", data: big }]));
  assert.throws(() => extractZip(zfile, { "w/big.bin": { dest: join(dir, "zbig.bin"), bytes: 4096 } }), /w\/big\.bin: more than the pinned 4096 bytes/);
  assert.equal(existsSync(join(dir, "zbig.bin")), false);
  // A deflated zip member at exactly its pinned size unpacks (maxOutputLength is not off by one).
  const exact = Buffer.alloc(4096, 7);
  writeFileSync(zfile, zip([{ name: "w/exact.bin", data: exact }]));
  extractZip(zfile, { "w/exact.bin": { dest: join(dir, "exact.bin"), bytes: 4096, sha256: sha(exact) } });
  assert.deepEqual(readFileSync(join(dir, "exact.bin")), exact);
});

test("fetchBounded lands a body up to its cap and refuses a longer one at the cap, leaving no .part", async () => {
  const dest = join(fixtureRoot({}), "a.bin");
  let pulled = 0;
  const endless = async () => new Response(new ReadableStream({ pull(c) { pulled++; c.enqueue(body); if (pulled > 50) c.close(); } }));
  await assert.rejects(fetchBounded("https://x/a", dest, { fetchFn: endless, maxBytes: 2500 }), /more than the allowed 2500 bytes/);
  assert.ok(pulled < 50, `stopped reading at the cap (${pulled} chunks)`);
  assert.equal(existsSync(`${dest}.part`), false);
  assert.equal(existsSync(dest), false);
  await fetchBounded("https://x/a", dest, { fetchFn: respond([body, body]), maxBytes: 2500 });
  assert.equal(readFileSync(dest).length, 2000);
  await assert.rejects(fetchBounded("https://x/a", join(fixtureRoot({}), "b.bin"), { fetchFn: respond([body]) }), /no size cap/);
});

test("extractZip with refuseUnsafe refuses an archive naming any path outside it, listed or not; unlisted entries are never inflated", () => {
  const dir = fixtureRoot({});
  const zfile = join(dir, "a.zip");
  const want = () => ({ "r/lib.so": { dest: join(dir, "out", "lib.so"), sha256: sha("lib") } });
  for (const bad of ["../evil", "r/../../evil", "/etc/evil", "C:/evil", "r\\..\\..\\evil"]) {
    writeFileSync(zfile, zip([{ name: "r/lib.so", data: "lib" }, { name: bad, data: "evil" }]));
    assert.throws(() => extractZip(zfile, want(), { refuseUnsafe: true }), /unsafe entry name/, bad);
    assert.equal(existsSync(join(dir, "out", "lib.so")), false, bad);
  }
  // Without the option an unlisted traversal name is skipped, as before.
  extractZip(zfile, want());
  // An unlisted entry with corrupt compressed data is never read.
  writeFileSync(zfile, zip([{ name: "r/other.so", comp: Buffer.from("not deflate data") }, { name: "r/lib.so", data: "lib" }]));
  const written = extractZip(zfile, want(), { refuseUnsafe: true });
  assert.deepEqual(written.map((w) => w.member), ["r/lib.so"]);
});

test("a download redirected from https to http, or to a host off the allowed list, is refused with no .part", async () => {
  const dest = join(fixtureRoot({}), "a.bin");
  const ending = (url) => async () => {
    const res = new Response(body);
    Object.defineProperty(res, "url", { value: url });
    return res;
  };
  await assert.rejects(fetchPinned("https://x/a", dest, sha(body), { fetchFn: ending("http://x/a"), bytes: body.length }), /redirected to http:\/\/x\/a/);
  await assert.rejects(fetchBounded("https://x/a", dest, { fetchFn: ending("https://y/a"), maxBytes: 2000, hosts: ["x"] }), /redirected to https:\/\/y\/a/);
  assert.equal(existsSync(`${dest}.part`), false);
  assert.equal(existsSync(dest), false);
  // Ending where it was asked, or on an allowed host, lands.
  await fetchBounded("https://x/a", dest, { fetchFn: ending("https://x/b"), maxBytes: 2000, hosts: ["x"] });
  assert.deepEqual(readFileSync(dest), body);
});
