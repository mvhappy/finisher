import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { crc32, inflateSync } from "node:zlib";
import { gradeCube, pngBytes, templateLottie, zipBytes, zlibStored } from "./layers-lib.mjs";
import { readPng } from "./look-lib.mjs";

// The layers scenario's fixtures are written in code: each writer must make a file its reader
// (the worker's PNG decoder, the dotLottie reader, the `.cube` parser) takes.

test("a PNG written here reads back pixel for pixel", () => {
  const dir = mkdtempSync(join(tmpdir(), "layers-lib-"));
  try {
    const px = (x, y) => [x * 40, y * 60, (x + y) * 10, x === 1 ? 0 : 255];
    const path = join(dir, "p.png");
    writeFileSync(path, pngBytes(5, 3, px));
    const { width, height, rgba } = readPng(path);
    assert.deepEqual([width, height], [5, 3]);
    for (let y = 0; y < 3; y++) for (let x = 0; x < 5; x++) assert.deepEqual([...rgba.subarray((y * 5 + x) * 4, (y * 5 + x) * 4 + 4)], px(x, y));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

/** The members of a stored zip, read through its central directory. */
function members(zip) {
  const end = zip.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const count = zip.readUInt16LE(end + 10);
  let pos = zip.readUInt32LE(end + 16);
  const out = {};
  for (let i = 0; i < count; i++) {
    assert.equal(zip.readUInt32LE(pos), 0x02014b50);
    const [crc, size, nameLen, local] = [zip.readUInt32LE(pos + 16), zip.readUInt32LE(pos + 20), zip.readUInt16LE(pos + 28), zip.readUInt32LE(pos + 42)];
    const name = zip.toString("utf8", pos + 46, pos + 46 + nameLen);
    assert.equal(zip.readUInt32LE(local), 0x04034b50);
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    const data = zip.subarray(start, start + size);
    assert.equal(crc32(data) >>> 0, crc, `${name}'s CRC`);
    out[name] = data.toString("utf8");
    pos += 46 + nameLen;
  }
  return out;
}

test("the dotLottie is a stored zip of its manifest and one animation with the fill slot", () => {
  assert.deepEqual(Object.keys(members(zipBytes([["a", "x"], ["b/c", "yz"]]))), ["a", "b/c"]);
  const m = members(templateLottie());
  assert.deepEqual(Object.keys(m), ["manifest.json", "animations/main.json"]);
  assert.equal(JSON.parse(m["manifest.json"]).animations[0].id, "main");
  const anim = JSON.parse(m["animations/main.json"]);
  assert.deepEqual([anim.w, anim.h, anim.fr, anim.op], [600, 200, 30, 120]);
  assert.deepEqual(Object.keys(anim.slots), ["fill"]);
  assert.equal(JSON.stringify(anim).match(/"sid":"fill"/g).length, 1);
});

test("the LUT is a 9³ cube with every value in its domain", () => {
  const lines = gradeCube().trim().split("\n");
  assert.ok(lines.includes("LUT_3D_SIZE 9"));
  const rows = lines.filter((l) => /^[0-9.]+ [0-9.]+ [0-9.]+$/.test(l));
  assert.equal(rows.length, 9 ** 3);
  for (const r of rows) for (const v of r.split(" ").map(Number)) assert.ok(v >= 0 && v <= 1, r);
});

test("stored zlib streams inflate back, across block boundaries", () => {
  for (const n of [0, 1, 65535, 65536, 200000]) {
    const data = Buffer.from(Array.from({ length: n }, (_, i) => (i * 7 + (i >> 9)) & 255));
    assert.deepEqual(inflateSync(zlibStored(data)), data, `${n} bytes`);
  }
});
