// The remote-ingest staging bindings (plan 2026-11-28-remote-ingest Task 2): a chunk streamed in
// pieces, the refusals that cut it back, one call at a time, a resume and a discard, through the
// wrapper `finisherd` calls. The semantics are tested natively (crates/fin-node/tests/ingest_staging.rs).
import { createHash, randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, onTestFinished, test } from "vitest";

import {
  blake3Hex,
  ingestDiscard,
  ingestFinish,
  ingestOpen,
  ingestPlacedName,
  ingestResume,
  ingestSweepTemps,
  ingestWrite,
} from "../index.js";
import { ingestPushGateForTest } from "./ingest-hooks.js";

let dir: string;
let n = 0;
let id: string;
beforeEach(() => {
  dir = realpathSync(mkdtempSync(join(tmpdir(), "fin-ingest-")));
  // Sessions are one table per process: each test takes its own ids.
  id = `t${process.pid}-${n++}-${createHash("sha256").update(dir).digest("hex").slice(0, 8)}`;
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

/** An MP4 head and `size - 24` random bytes. */
function media(size: number): Buffer {
  const head = Buffer.from("000000186674797069736f6d0000020069736f6d69736f32", "hex");
  return Buffer.concat([head, randomBytes(size - head.length)]);
}

const hashOf = (b: Buffer) => `blake3:${blake3Hex(b)}`;
const data = () => join(dir, id, "data");

test("a chunk streams in pieces, a resume rebuilds and a discard removes", async () => {
  const bytes = media(300_000);
  await ingestOpen(dir, id, bytes.length);
  const w = await ingestWrite(id, 0, 200_000, hashOf(bytes.subarray(0, 200_000)));
  for (let at = 0; at < 200_000; at += 65_536) await w.push(bytes.subarray(at, Math.min(at + 65_536, 200_000)));
  expect(await w.end()).toBe(200_000);
  await expect(w.push(bytes.subarray(0, 1))).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  await expect(ingestWrite(id, 0, 10, hashOf(bytes.subarray(0, 10)))).rejects.toMatchObject({
    code: "INGEST_OFFSET",
    details: { expected: 200_000 },
  });
  // The process restarted: a resume at a shorter committed offset cuts the tail.
  expect(await ingestResume(dir, id, bytes.length, 150_000)).toBe(150_000);
  expect(statSync(data()).size).toBe(150_000);
  const rest = await ingestWrite(id, 150_000, 150_000, hashOf(bytes.subarray(150_000)));
  await rest.push(bytes.subarray(150_000));
  expect(await rest.end()).toBe(300_000);
  expect(readFileSync(data()).equals(bytes)).toBe(true);
  await ingestDiscard(dir, id);
  expect(existsSync(join(dir, id))).toBe(false);
  await expect(ingestWrite(id, 0, 1, hashOf(bytes.subarray(0, 1)))).rejects.toMatchObject({ code: "INGEST_NOT_FOUND" });
});

test("refusals cut the chunk back and one call runs at a time", async () => {
  const bytes = media(4096);
  await ingestOpen(dir, id, bytes.length);
  const bad = await ingestWrite(id, 0, 4096, hashOf(Buffer.from("other")));
  await bad.push(bytes);
  await expect(bad.end()).rejects.toMatchObject({ code: "INGEST_CHUNK_HASH", details: { offset: 0 } });
  expect(statSync(data()).size).toBe(0);
  const w = await ingestWrite(id, 0, 4096, hashOf(bytes));
  await expect(ingestWrite(id, 0, 4096, hashOf(bytes))).rejects.toMatchObject({ code: "INGEST_BUSY" });
  await expect(ingestDiscard(dir, id)).rejects.toMatchObject({ code: "INGEST_BUSY" });
  await w.push(bytes.subarray(0, 1000));
  await w.abort();
  expect(statSync(data()).size).toBe(0);
  // A real ELF head: its magic and class bytes, then NULs (all text would sniff as a LUT).
  const elf = Buffer.alloc(4096, 0);
  elf.write("7f454c46020101", "hex");
  const e = await ingestWrite(id, 0, 4096, hashOf(elf));
  await expect(e.push(elf)).rejects.toMatchObject({ code: "ASSET_TYPE_UNSUPPORTED" });
  expect(statSync(data()).size).toBe(0);
  await expect(ingestOpen(dir, "a/b", 1)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  await expect(ingestOpen(dir, `${id}x`, 1.5)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  await ingestDiscard(dir, id);
});

test("a push is reserved before its copy and a piece is at most 1 MiB", async () => {
  const bytes = media(3 << 20);
  await ingestOpen(dir, id, bytes.length);
  const w = await ingestWrite(id, 0, 2 << 20, hashOf(bytes.subarray(0, 2 << 20)));
  // Two pushes not awaited: the second is refused at once, uncopied. The gate holds the first
  // push's task on the pool, its reservation taken, so the second always meets it.
  ingestPushGateForTest(true);
  let first: Promise<void>;
  try {
    first = w.push(bytes.subarray(0, 1 << 20));
    await expect(w.push(bytes.subarray(1 << 20, 2 << 20))).rejects.toMatchObject({ code: "INGEST_BUSY" });
  } finally {
    ingestPushGateForTest(false);
  }
  await first;
  await w.push(bytes.subarray(1 << 20, 2 << 20));
  expect(await w.end()).toBe(2 << 20);
  // A piece over 1 MiB ends its chunk, cut back.
  const big = await ingestWrite(id, 2 << 20, 1 << 20, hashOf(bytes.subarray(2 << 20)));
  await expect(big.push(Buffer.alloc((1 << 20) + 1))).rejects.toMatchObject({ code: "INVALID_REQUEST", details: { reason: "pieceTooLarge" } });
  await expect(big.push(bytes.subarray(2 << 20, (2 << 20) + 1))).rejects.toMatchObject({ code: "INVALID_REQUEST" });
  expect(statSync(data()).size).toBe(2 << 20);
  await expect(ingestWrite(id, 0, 1, hashOf(bytes.subarray(0, 1)))).rejects.toMatchObject({ code: "INGEST_OFFSET" });
  await ingestDiscard(dir, id);
});

test("a finished upload is placed content-named beneath sources/", async () => {
  const bytes = media(100_000);
  const stage = dir;
  const project = realpathSync(mkdtempSync(join(tmpdir(), "fin-ingest-project-")));
  onTestFinished(() => rmSync(project, { recursive: true, force: true }));
  const { dev, ino } = statSync(project, { bigint: true });
  await ingestOpen(stage, id, bytes.length);
  const w = await ingestWrite(id, 0, bytes.length, hashOf(bytes));
  await w.push(bytes);
  await w.end();
  const request = {
    dir: stage,
    sessionId: id,
    expected: hashOf(bytes),
    projectRoot: project,
    rootIdentity: { dev, ino },
    name: "clip.mp4",
    tempName: ".~fin-01JDZ8X9Q00000000000000000.tmp",
  };
  await expect(ingestFinish({ ...request, expected: hashOf(Buffer.from("x")) })).rejects.toMatchObject({
    code: "INGEST_HASH_MISMATCH",
  });
  const name = ingestPlacedName("clip.mp4", hashOf(bytes));
  expect(name).toBe(`clip-${blake3Hex(bytes).slice(0, 16)}.mp4`);
  expect(() => ingestPlacedName("", hashOf(bytes))).toThrow(expect.objectContaining({ code: "INGEST_PLACE_REFUSED" }));
  const placed = await ingestFinish(request);
  expect(placed).toMatchObject({ name, created: true, moved: true, bytes: bytes.length, contentHash: hashOf(bytes) });
  expect(placed.fingerprint).toMatch(/^fp2:[0-9a-f]{64}$/);
  expect(readFileSync(join(project, "sources", name)).equals(bytes)).toBe(true);
  expect(existsSync(join(stage, id))).toBe(false);
  expect(await ingestSweepTemps(project, { dev, ino }, [])).toEqual([]);
  expect(readdirSync(join(project, "sources"))).toEqual([name]);
  await expect(ingestSweepTemps(project, { dev, ino: ino + 1n }, [])).rejects.toMatchObject({
    code: "INGEST_PLACE_REFUSED",
    details: { reason: "rootMoved" },
  });
});
