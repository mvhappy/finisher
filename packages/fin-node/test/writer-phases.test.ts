// The lifted single writer in the engine (U2 stage 3 Task 10, (a′); spec 4 §4.9.7 check 1): a
// write runs its folder phase (lease acquisition, D2's pass, the fence) without the engine's
// store mutex and takes it only for its transaction. While one write's phase is held at a step,
// a write to another branch commits, reads and status return, and the maintenance tick runs.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { Engine } from "../index.js";

let tmp: string;
let engines: Engine[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "fin-node-phases-"));
});

afterEach(async () => {
  for (const e of engines) await e.close().catch(() => undefined);
  engines = [];
  rmSync(tmp, { recursive: true, force: true });
});

function tx(txId: string, branch: string, baseRev: number, ops: unknown[]): string {
  return JSON.stringify({ txId, author: "test", branch, baseRev, schemaVersion: SCHEMA_VERSION, ops });
}

const addAsset = (n: number) => ({
  op: "asset.add",
  id: "$a",
  location: { root: { kind: "project" }, path: `media/${n}.mov` },
  duration: "600",
  video: { width: 1920, height: 1080, rate: "30" },
  audio: null,
  fingerprint: `fp2:${String(n).padStart(64, "f")}`,
});

const json = async <T = any>(p: Promise<string>): Promise<T> => JSON.parse(await p) as T; // eslint-disable-line @typescript-eslint/no-explicit-any

async function until(what: string, ok: () => boolean, ms = 10_000): Promise<void> {
  const end = Date.now() + ms;
  while (!ok()) {
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 5));
  }
}

/** A project with `main` written and a branch `side` whose lease the engine let go. */
async function project(): Promise<{ e: Engine; side: string }> {
  const e = await Engine.create(join(tmp, "server-data"), join(tmp, "Project"), "Demo", "30");
  engines.push(e);
  await e.commit(tx("t0", "main", 0, [addAsset(0)]));
  const made = await json(e.branchCreate(JSON.stringify({ txId: "b1", author: "test", name: "side", from: "main" })));
  const side: string = made.branchInfo.id;
  // Every poll takes the lease of a branch with rows to export (an export is a write), and a
  // write to a branch held already has no acquisition (nor its pass) for the hold to stop
  // (#1014): `side`'s rows are exported (2 s after its write) before its lease goes, so only the
  // write under test takes it again.
  const exported = (s: Status) => s.branches.some((b) => b.branch === side && b.exportedThrough === b.head);
  while (!exported(await json<Status>(e.status()))) await new Promise((r) => setTimeout(r, 50));
  e.releaseLeaseForTest(side);
  expect((await json<Status>(e.status())).leases[side]).toBeUndefined();
  return { e, side };
}

type Status = { branches: { branch: string; head: number; exportedThrough: number }[]; leases: Record<string, unknown> };

/**
 * Until `write` stops at the step `holdNextWritePhaseForTest` armed. No deadline (the test's
 * timeout guards a hang): a write that ends without stopping there fails here at once (#1014).
 */
async function heldUntil(e: Engine, write: Promise<unknown>, what: string): Promise<void> {
  let ended = false;
  void write.then(
    () => (ended = true),
    () => (ended = true),
  );
  while (!e.writePhaseHeldForTest()) {
    if (ended) throw new Error(`${what} ended without stopping at its held step`);
    await new Promise((r) => setTimeout(r, 5));
  }
}

describe("a write's folder phase holds no store", () => {
  for (const step of ["acquire", "pass", "fence"] as const) {
    test(`held at ${step}: another branch commits, reads, status and the tick run`, async () => {
      const { e, side } = await project();
      e.holdNextWritePhaseForTest(step);
      const held = e.commit(tx("w1", side, 2, [addAsset(1)]));
      await heldUntil(e, held, `the write held at ${step}`);
      const other = await json(e.commit(tx("m1", "main", 1, [addAsset(2)])));
      expect(other.rev).toBe(2);
      expect((await json(e.snapshot("main"))).rev).toBe(2);
      expect((await json(e.status())).projectId).toBe(e.projectId);
      const ticks = e.ticksForTest();
      await until("a tick", () => e.ticksForTest() > ticks);
      e.releaseWritePhaseForTest();
      expect((await json(held)).rev).toBe(3);
    });
  }
});
