// An export's pre-submit facts (6E plan Task 7a): `Engine.renderFacts` over the real binding:
// the head or a given rev, each original's state and fingerprint, the range checks, and
// nothing written (the native tests in `crates/fin-node/tests/render_facts.rs` cover the rest).
import { mkdtempSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type RenderFacts, SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, expect, test } from "vitest";
import { blake3Hex, Engine, type FinNodeError } from "../index.js";

let tmp: string;
let engine: Engine | undefined;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-node-facts-")));
  process.env.FIN_FONTS_OFFLINE = "1";
});

afterEach(async () => {
  await engine?.close();
  engine = undefined;
  delete process.env.FIN_FONTS_OFFLINE;
  rmSync(tmp, { recursive: true, force: true });
});

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
const video = { width: 160, height: 90, rate: "30" };
const clip = (id: string, asset: string, at: string) => ({ op: "clip.insert", id, track: "t1", at, asset, sourceIn: "0", duration: "5" });

async function rejection(p: Promise<unknown>): Promise<FinNodeError> {
  try {
    await p;
  } catch (e) {
    return e as FinNodeError;
  }
  throw new Error("expected a rejection");
}

/** The fast fingerprint (`fp2`) of a file under 192 KiB: BLAKE3 of its size and the whole file. */
function smallFingerprint(bytes: Buffer): string {
  const head = Buffer.alloc(8);
  head.writeBigUInt64LE(BigInt(bytes.length), 0);
  return `fp2:${blake3Hex(Buffer.concat([head, bytes]))}`;
}

/** The linked folder at `tmp` the originals are named below (arch D40). */
const FOLDER = "01jf0000000000000000000tmp";
const inFolder = (path: string) => ({ root: { kind: "folder", id: FOLDER }, path });

test("facts at the head and at a rev; missing originals listed; nothing written", async () => {
  const sd = join(tmp, "sd");
  const dir = join(tmp, "p");
  const roots = JSON.stringify({ project: dir, libraries: {}, folders: { [FOLDER]: tmp } });
  const e = (engine = await Engine.create(sd, dir, "Facts", "30"));
  const a1 = join(tmp, "a1.mov");
  writeFileSync(a1, "twelve bytes");
  const fp = smallFingerprint(Buffer.from("twelve bytes"));
  // Minted ids carry the device tag (spec 4 §4.9.1): `a1_<tag>`, `a2_<tag>`.
  const first = JSON.parse(await e.commit(tx("t1", 0, [{ op: "asset.add", id: "$a1", location: inFolder("a1.mov"), duration: "10", video, fingerprint: fp }, clip("$c1", "$a1", "0")])));
  const asset1: string = first.bindings.$a1;
  const head = JSON.parse(await e.renderFacts(roots, "main", "tl1")) as RenderFacts;
  expect(head.rev).toBe(1);
  expect(head.range).toMatchObject({ from: "0", to: "5", frames: 150 });
  expect(head.originals).toEqual([{ asset: asset1, kind: "media", state: "ok", fingerprint: fp, fingerprintMatches: true, probeError: expect.any(String) }]);

  const second = JSON.parse(
    await e.commit(tx("t2", 1, [{ op: "asset.add", id: "$a2", location: inFolder("gone.mov"), duration: "10", video, fingerprint: `fp2:${"0".repeat(64)}` }, clip("$c2", "$a2", "5")])),
  );
  const asset2: string = second.bindings.$a2;
  const later = JSON.parse(await e.renderFacts(roots, "main", "tl1", "0", "10")) as RenderFacts;
  expect(later.rev).toBe(2);
  expect(later.originals.map((o) => [o.asset, o.state])).toEqual([[asset1, "ok"], [asset2, "missing"]]);
  // At rev 1 the later commit is not there.
  const atOne = JSON.parse(await e.renderFacts(roots, "main", "tl1", null, null, { rev: 1 })) as RenderFacts;
  expect(atOne).toEqual(head);

  expect((await rejection(e.renderFacts(roots, "main", "tl1", "0", "11"))).code).toBe("INVALID_RANGE");
  expect((await rejection(e.renderFacts(roots, "main", "tl1", "x"))).code).toBe("INVALID_TIME");
  expect((await rejection(e.renderFacts(roots, "main", "tl1", null, null, { rev: 9 }))).code).toBe("REV_UNAVAILABLE");
  expect((await rejection(e.renderFacts(roots, "main", "tl1", null, null, { rev: 1.5 }))).code).toBe("INVALID_REQUEST");
  expect((await rejection(e.renderFacts(roots, "main", "nope"))).code).toBe("NOT_FOUND");
  expect(readdirSync(sd)).not.toContain("jobs");
});
