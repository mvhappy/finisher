// A person's own `seenRev` (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 8): a client
// that keeps its own cursor (a person's `fin`) sends `tx.seenRev` with `seenGeneration` beside the
// tx, and the store judges it at that generation; without one it is refused `INVALID_OP`.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CommittedTx } from "@finisher/core-types";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { addAsset, connectProved, insert, type NdjsonClient, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";

let tmp: string;
const servers: RunningServer[] = [];
const clients: NdjsonClient[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-tx-seen-person-"));
});

afterEach(async () => {
  await Promise.all(clients.splice(0).map((c) => c.close().catch(() => undefined)));
  for (const s of servers.splice(0)) await s.stop();
  rmSync(tmp, { recursive: true, force: true });
});

type Generation = { incarnation: string; n: number };

describe("a person's seenRev", () => {
  test("is judged at the seenGeneration it sends, and refused without one", async () => {
    const s = await startServer(join(tmp, "sd"));
    servers.push(s);
    const c = await connectProved(s);
    clients.push(c);
    const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
    const head = async () => ok<{ rev: number; generation: Generation }>(await c.call("snapshot.get", { projectId, branch: "main" }));
    const send = async (t: Record<string, unknown>, extra: Record<string, unknown> = {}) => c.call("tx.commit", { projectId, tx: t, generation: (await head()).generation, ...extra });
    const asset = ok<CommittedTx>(await send(tx("t-asset", 0, [addAsset()]))).bindings.$a!;
    const made = ok<CommittedTx>(await send({ ...tx("t-clip", 1, [insert(0, 4, asset)]), author: "bob" }));
    const clip = made.bindings.$c!;
    const read = await head();
    // Ann trims the clip after Bob read the branch; Bob, unaware, trims its other edge.
    const trim = (edge: string, delta: string) => ({ op: "clip.trim", clip, edge, delta });
    ok(await send({ ...tx("t-ann", read.rev, [trim("end", "-1")]), author: "ann" }));
    const bobs = { ...tx("t-bob", read.rev + 1, [trim("start", "1/2")]), author: "bob", seenRev: read.rev };
    // Without `seenGeneration`: refused, nothing judged.
    const bare = await send(bobs);
    expect(bare.ok).toBe(false);
    expect(bare.ok ? undefined : bare.error).toMatchObject({ code: "INVALID_OP", details: { field: "seenGeneration" } });
    // With it: Ann's change is named.
    const refused = await send(bobs, { seenGeneration: read.generation });
    expect(refused.ok).toBe(false);
    const error = refused.ok ? undefined : (refused.error as { code: string; details: { conflicts: { reason: string; details: { since: { author: string; rev: number } } }[] } });
    expect(error?.code).toBe("CONFLICT");
    expect(error?.details.conflicts[0]?.reason).toBe("CHANGED_SINCE_SEEN");
    expect(error?.details.conflicts[0]?.details.since).toMatchObject({ author: "ann", rev: read.rev + 1 });
    // Read again: it commits, and answers how far Bob's cursor may move.
    const now = await head();
    const done = ok<CommittedTx & { seenThrough?: number }>(await send({ ...bobs, txId: "t-bob2", seenRev: now.rev }, { seenGeneration: now.generation }));
    expect(done.seenThrough).toBe(done.rev);
  });
});
