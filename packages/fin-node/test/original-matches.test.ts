// `originalMatches` (#583): whether a file is the one a manifest records, judged by the look
// worker's own opener (fin-library's `open_absolute`), so finisherd and the worker never judge a
// font asset file differently (a ReFS 128-bit id; a handle without an id).
import { mkdtempSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { originalMatches } from "../index.js";

const WIN = process.platform === "win32";
let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-node-original-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));

/** What a manifest records of `path` off Windows: the inode as 8 big-endian bytes. */
function recordedUnix(path: string): { size: number; mtimeNs: string; fileId: string } {
  const st = statSync(path, { bigint: true });
  const id = Buffer.alloc(8);
  id.writeBigUInt64BE(st.ino);
  return { size: Number(st.size), mtimeNs: st.mtimeNs.toString(), fileId: id.toString("base64") };
}

test.skipIf(WIN)("the recorded file matches; another size, mtime or id does not", async () => {
  const p = join(tmp, "face.ttf");
  writeFileSync(p, "font bytes");
  const r = recordedUnix(p);
  expect(await originalMatches(p, r)).toBe(true);
  expect(await originalMatches(p, { ...r, size: r.size + 1 })).toBe(false);
  expect(await originalMatches(p, { ...r, mtimeNs: (BigInt(r.mtimeNs) + 1n).toString() })).toBe(false);
  const other = Buffer.from(r.fileId, "base64");
  other.writeUInt8(other.readUInt8(7) ^ 1, 7);
  expect(await originalMatches(p, { ...r, fileId: other.toString("base64") })).toBe(false);
  // Without an id, size and mtime decide (Decision 22), as the worker's opener.
  expect(await originalMatches(p, { size: r.size, mtimeNs: r.mtimeNs })).toBe(true);
  expect(await originalMatches(p, { size: r.size, mtimeNs: r.mtimeNs, fileId: null })).toBe(true);
});

test.runIf(WIN)("on Windows the whole 128-bit FileIdInfo id is compared, its high half too (#583)", async () => {
  const p = join(tmp, "face.ttf");
  writeFileSync(p, "font bytes");
  const st = statSync(p, { bigint: true });
  // On NTFS the opener's id is Node's 64-bit file index, little-endian, then a zero high half.
  const id = Buffer.alloc(16);
  id.writeBigUInt64LE(st.ino, 0);
  const r = { size: Number(st.size), mtimeNs: st.mtimeNs.toString(), fileId: id.toString("base64") };
  expect(await originalMatches(p, r)).toBe(true);
  // What a ReFS id's high half would be: more than Node's index shows, and another file.
  const high = Buffer.from(id);
  high[15] = 0x80;
  expect(await originalMatches(p, { ...r, fileId: high.toString("base64") })).toBe(false);
});

test("never rejects: what the worker would refuse is false", async () => {
  const p = join(tmp, "face.ttf");
  writeFileSync(p, "font bytes");
  const st = statSync(p, { bigint: true });
  const r = { size: Number(st.size), mtimeNs: st.mtimeNs.toString() };
  // A record the worker could not parse (no mtime), a relative path, a missing file.
  expect(await originalMatches(p, { size: r.size })).toBe(false);
  expect(await originalMatches("face.ttf", r)).toBe(false);
  expect(await originalMatches(join(tmp, "gone.ttf"), r)).toBe(false);
  // A link to the file is never the file.
  const link = join(tmp, "link.ttf");
  try {
    symlinkSync(p, link);
  } catch {
    return; // Windows without the symlink privilege
  }
  expect(await originalMatches(link, r)).toBe(false);
});

test("never rejects whatever a JavaScript caller passes", async () => {
  const p = join(tmp, "face.ttf");
  writeFileSync(p, "font bytes");
  // Neither a missing record nor one JSON cannot spell rejects (the `.d.ts`: never rejects).
  await expect(originalMatches(p, null as never)).resolves.toBe(false);
  await expect(originalMatches(p, { size: 10, mtimeNs: 5n as never })).resolves.toBe(false);
});
