// `tx.commit`'s idempotency key is bound to its branch through the server too (readiness audit
// NODE-7, owner decision D3): a client that sends no `argsHash` and reuses a `txId` on another
// branch gets `IDEM_KEY_REUSED`, not the other branch's commit as a silent no-op.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { CommittedTx } from "@finisher/core-types";
import { afterEach, beforeEach, expect, test } from "vitest";
import { addAsset, commit, connectProved, type NdjsonClient, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";

let tmp: string;
const servers: RunningServer[] = [];
const clients: NdjsonClient[] = [];

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-tx-idem-"));
});

afterEach(async () => {
  await Promise.all(clients.splice(0).map((c) => c.close().catch(() => undefined)));
  for (const s of servers.splice(0)) await s.stop();
  rmSync(tmp, { recursive: true, force: true });
});

test("the same txId on another branch answers IDEM_KEY_REUSED", async () => {
  const s = await startServer(join(tmp, "sd"));
  servers.push(s);
  const c = await connectProved(s);
  clients.push(c);
  const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
  ok(await commit(c, projectId, tx("t-0", 0, [addAsset()])));
  const feature = ok<{ branchInfo: { id: string } }>(await c.call("branch.create", { projectId, txId: "b1", author: "ann", name: "feature", from: "main" })).branchInfo.id;
  const first = ok<CommittedTx>(await commit(c, projectId, tx("k1", 2, [addAsset("$b")])));
  const other = await commit(c, projectId, { ...tx("k1", 0, [addAsset("$b")]), branch: "feature" });
  expect(other.ok).toBe(false);
  expect((other as { error: { code: string; details: unknown } }).error).toMatchObject({
    code: "IDEM_KEY_REUSED",
    details: { txId: "k1", branch: "main", requestedBranch: feature },
  });
  // The same key on its own branch still replays its commit.
  expect(ok<CommittedTx>(await commit(c, projectId, tx("k1", 2, [addAsset("$b")]))).rev).toBe(first.rev);
});
