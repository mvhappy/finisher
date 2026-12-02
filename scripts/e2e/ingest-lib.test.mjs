import { test } from "node:test";
import assert from "node:assert/strict";
import { hashOf, MIB, pollUntil, wavBytes } from "./ingest-lib.mjs";

test("wavBytes is a WAV of exactly the size asked, with a data chunk that fills it", () => {
  const b = wavBytes(MIB);
  assert.equal(b.length, MIB);
  assert.equal(b.toString("ascii", 0, 4), "RIFF");
  assert.equal(b.readUInt32LE(4), MIB - 8);
  assert.equal(b.toString("ascii", 36, 40), "data");
  assert.equal(b.readUInt32LE(40), MIB - 44);
});

test("hashOf is blake3 in the protocol's form (the empty input's published vector)", () => {
  assert.equal(hashOf(Buffer.alloc(0)), "blake3:af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
});

test("pollUntil answers the first truthy value and fails at its bound", async () => {
  let n = 0;
  assert.equal(await pollUntil("three polls", () => (++n === 3 ? "ok" : undefined), 5_000, 1), "ok");
  await assert.rejects(pollUntil("never", () => false, 30, 5), /timed out waiting for never/);
});
