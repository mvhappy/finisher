// `commitGuarded` (#317, arch D39, D49): a client's write goes out only when its copy of the
// branch may write (`Session.writable()`); a partial copy is refused `NEWER_FORMAT
// {class: "additive"}` by its own core and nothing is sent.
import { describe, expect, it, vi } from "vitest";
import type { FinErrorLike, TxCommitParams } from "../src/session/rpc.ts";
import { commitGuarded, type WritableHandle } from "../src/session/write.ts";

const GENERATION = { incarnation: "01jxyz", n: 3 };
const TX = { txId: "t1", author: "a", branch: "main", baseRev: 7, schemaVersion: 9, ops: [] } as unknown as TxCommitParams["tx"];

function handle(refusal?: FinErrorLike): WritableHandle {
  return {
    rev: 7,
    generation: JSON.stringify(GENERATION),
    apply: () => 8,
    writable: () => {
      if (refusal !== undefined) throw refusal;
    },
  };
}

const partial: FinErrorLike = {
  code: "NEWER_FORMAT",
  message: "read-only",
  details: { kind: "branch", class: "additive", sinceRev: 5, schemaVersion: 10, supported: 9 },
};

describe("commitGuarded", () => {
  it("guarded_commit_sends_with_the_handles_generation", async () => {
    const record = { rev: 8 };
    const txCommit = vi.fn(async () => record as never);
    const out = await commitGuarded({ current: () => handle() }, { txCommit }, { projectId: "p1", tx: TX });
    expect(out).toBe(record);
    expect(txCommit).toHaveBeenCalledExactlyOnceWith({ projectId: "p1", tx: TX, generation: GENERATION });
  });

  it("partial_copy_is_refused_before_anything_is_sent", async () => {
    const txCommit = vi.fn(async () => ({}) as never);
    await expect(commitGuarded({ current: () => handle(partial) }, { txCommit }, { projectId: "p1", tx: TX })).rejects.toEqual(partial);
    expect(txCommit).not.toHaveBeenCalled();
  });

  it("a_handle_without_a_generation_is_refused", async () => {
    const txCommit = vi.fn(async () => ({}) as never);
    const h = { ...handle(), generation: undefined };
    await expect(commitGuarded({ current: () => h }, { txCommit }, { projectId: "p1", tx: TX })).rejects.toMatchObject({ code: "INVALID_FORMAT" });
    expect(txCommit).not.toHaveBeenCalled();
  });
});
