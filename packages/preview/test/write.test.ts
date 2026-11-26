// `commitGuarded` (#317, arch D39, D49): a client's write goes out only when its copy of the
// branch may write (`Session.writable()`); a partial copy is refused `NEWER_FORMAT
// {class: "additive"}` by its own core and nothing is sent. A client one model step ahead (#720):
// every refusal goes to the copy's own core (`serverRefused`), which makes the older server's
// `SCHEMA_VERSION` refusal of its newer stamp the final `SERVER_TOO_OLD` (fin-wasm's
// `session_ahead` tests that decision); a server that meets its floor (sent as
// `tx.minSchemaVersion`, owner ruling option 1) refuses an edit it cannot read with
// `EDIT_TOO_NEW`, for that edit only. The handles here stand in for that core.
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
    sendFloor: () => undefined,
    serverRefused: () => undefined,
  };
}

/** A handle whose core, as fin-wasm's, keeps a final `SCHEMA_VERSION {expected < own}` refusal. */
function aheadHandle(): WritableHandle & { refused: Array<[unknown, number]> } {
  let final: FinErrorLike | undefined;
  const refused: Array<[unknown, number]> = [];
  return {
    ...handle(),
    refused,
    writable: () => {
      if (final !== undefined) throw final;
    },
    serverRefused: (json, own) => {
      const e = JSON.parse(json) as FinErrorLike;
      refused.push([e, own]);
      const expected = (e.details as { expected?: number } | undefined)?.expected;
      if (e.code !== "SCHEMA_VERSION" || expected === undefined || expected >= own) return;
      final = { code: "SERVER_TOO_OLD", message: "m", details: { serverSchema: expected, clientSchema: own }, fix: `update the server to model schema ${own}` };
      throw final;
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

  it("older_server_refusal_is_server_too_old_once", async () => {
    const tx = { ...(TX as object), schemaVersion: 11 } as TxCommitParams["tx"];
    const refusal: FinErrorLike = { code: "SCHEMA_VERSION", message: "ops of model schema 11 cannot be read at schema 10", details: { expected: 10, actual: 11 } };
    const txCommit = vi.fn(async () => {
      throw refusal;
    });
    const h = aheadHandle();
    const session = { current: () => h };
    const want = { code: "SERVER_TOO_OLD", details: { serverSchema: 10, clientSchema: 11 }, fix: "update the server to model schema 11" };
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).rejects.toMatchObject(want);
    // The core was told the refusal's code and details, and the tx's version.
    expect(h.refused).toEqual([[{ code: "SCHEMA_VERSION", details: { expected: 10, actual: 11 } }, 11]]);
    // Final, kept by the core: the next write on the same copy is refused before anything is sent.
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).rejects.toMatchObject(want);
    expect(txCommit).toHaveBeenCalledTimes(1);
    // A copy read again (a new handle) asks the server afresh.
    await expect(commitGuarded({ current: () => aheadHandle() }, { txCommit }, { projectId: "p1", tx })).rejects.toMatchObject(want);
    expect(txCommit).toHaveBeenCalledTimes(2);
  });

  it("schema_refusal_not_below_the_clients_own_passes_through", async () => {
    let refusal: FinErrorLike | undefined;
    const txCommit = vi.fn(async () => {
      throw refusal;
    });
    const h = aheadHandle();
    const session = { current: () => h };
    for (const expected of [9, 10]) {
      refusal = { code: "SCHEMA_VERSION", message: "too old", details: { expected, actual: 9 } };
      await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx: TX })).rejects.toBe(refusal);
    }
    expect(txCommit).toHaveBeenCalledTimes(2);
  });

  it("a_transport_failure_is_not_a_refusal", async () => {
    const lost = new Error("the connection to the server closed");
    const txCommit = vi.fn(async () => {
      throw lost;
    });
    const h = aheadHandle();
    await expect(commitGuarded({ current: () => h }, { txCommit }, { projectId: "p1", tx: TX })).rejects.toBe(lost);
    expect(h.refused, "nothing the core judges").toEqual([]);
  });

  it("server_too_old_from_the_core_sends_nothing", async () => {
    const tooOld: FinErrorLike = { code: "SERVER_TOO_OLD", message: "m", details: { serverSchema: 8, clientSchema: 10 }, fix: "update the server to model schema 10" };
    const txCommit = vi.fn(async () => ({}) as never);
    await expect(commitGuarded({ current: () => handle(tooOld) }, { txCommit }, { projectId: "p1", tx: TX })).rejects.toEqual(tooOld);
    expect(txCommit).not.toHaveBeenCalled();
  });

  it("a_tx_to_a_server_behind_carries_the_handles_floor", async () => {
    const tx = { ...(TX as object), schemaVersion: 11 } as TxCommitParams["tx"];
    const txCommit = vi.fn(async (_p: TxCommitParams) => ({ rev: 8 }) as never);
    const sendFloor = vi.fn((v: number) => (v === 11 ? 10 : undefined));
    await commitGuarded({ current: () => ({ ...handle(), sendFloor }) }, { txCommit }, { projectId: "p1", tx });
    expect(sendFloor).toHaveBeenCalledWith(11);
    expect(txCommit).toHaveBeenCalledExactlyOnceWith({ projectId: "p1", tx: { ...(tx as object), minSchemaVersion: 10 }, generation: GENERATION });
    // No floor (a server at the client's version): the tx as given.
    await commitGuarded({ current: () => ({ ...handle(), sendFloor: () => undefined }) }, { txCommit }, { projectId: "p1", tx });
    await commitGuarded({ current: () => handle() }, { txCommit }, { projectId: "p1", tx });
    expect(txCommit.mock.calls.slice(1).map(([p]) => p.tx)).toEqual([tx, tx]);
  });

  it("edit_too_new_is_per_edit_and_the_session_stays_writable", async () => {
    const tx = { ...(TX as object), schemaVersion: 11 } as TxCommitParams["tx"];
    const refusal: FinErrorLike = {
      code: "EDIT_TOO_NEW",
      message: "the server runs Finisher model 10, which cannot read the op skew.probe of model 11: server update needed for this edit",
      details: { serverSchema: 10, clientSchema: 11, op: "skew.probe" },
      fix: "update the server to model schema 11",
    };
    let refuse = true;
    const txCommit = vi.fn(async () => {
      if (refuse) throw refusal;
      return { rev: 8 } as never;
    });
    const h = { ...aheadHandle(), sendFloor: () => 10 };
    const session = { current: () => h };
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).rejects.toBe(refusal);
    expect(h.refused.map(([e]) => (e as FinErrorLike).code), "the core heard it and kept nothing").toEqual(["EDIT_TOO_NEW"]);
    // Not final: the next edit is sent and committed on the same copy.
    refuse = false;
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).resolves.toEqual({ rev: 8 });
    expect(txCommit).toHaveBeenCalledTimes(2);
  });
});
