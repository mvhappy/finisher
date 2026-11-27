import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { createReadStream } from "node:fs";
import { join } from "node:path";
import { gunzipSync, gzipSync } from "node:zlib";
import { extractTarGz, fetchPinned, scanTarGz } from "./archive.mjs";
import { sha, tarGz } from "./archive-fixture.mjs";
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
