// `commitGuarded` (#317, arch D39, D49): a client's write goes out only when its copy of the
// branch may write (`Session.writable()`); a partial copy is refused `NEWER_FORMAT
// {class: "additive"}` by its own core and nothing is sent. A client one model step ahead (#720):
// the older server's `SCHEMA_VERSION` refusal of its newer stamp is the final `SERVER_TOO_OLD`;
// a server that meets its floor (sent as `tx.minSchemaVersion`, owner ruling option 1) refuses an
// edit it cannot read with `EDIT_TOO_NEW`, for that edit only.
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

  it("older_server_refusal_is_server_too_old_once", async () => {
    const tx = { ...(TX as object), schemaVersion: 11 } as TxCommitParams["tx"];
    const refusal: FinErrorLike = { code: "SCHEMA_VERSION", message: "ops of model schema 11 cannot be read at schema 10", details: { expected: 10, actual: 11 } };
    const txCommit = vi.fn(async () => {
      throw refusal;
    });
    const h = handle();
    const session = { current: () => h };
    const want = { code: "SERVER_TOO_OLD", details: { serverSchema: 10, clientSchema: 11 }, fix: "update the server to model schema 11" };
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).rejects.toMatchObject(want);
    // Final: the next write on the same session is refused before anything is sent.
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).rejects.toMatchObject(want);
    expect(txCommit).toHaveBeenCalledTimes(1);
    // A copy read again (a new handle) asks the server afresh.
    await expect(commitGuarded({ current: () => handle() }, { txCommit }, { projectId: "p1", tx })).rejects.toMatchObject(want);
    expect(txCommit).toHaveBeenCalledTimes(2);
  });

  it("schema_refusal_not_below_the_clients_own_passes_through", async () => {
    let refusal: FinErrorLike | undefined;
    const txCommit = vi.fn(async () => {
      throw refusal;
    });
    const h = handle();
    const session = { current: () => h };
    for (const expected of [9, 10]) {
      refusal = { code: "SCHEMA_VERSION", message: "too old", details: { expected, actual: 9 } };
      await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx: TX })).rejects.toBe(refusal);
    }
    expect(txCommit).toHaveBeenCalledTimes(2);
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
    // No floor (a server at the client's version, or a build without `sendFloor`): the tx as given.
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
    const h = { ...handle(), sendFloor: () => 10 };
    const session = { current: () => h };
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).rejects.toBe(refusal);
    // Not final: the next edit is sent and committed on the same copy.
    refuse = false;
    await expect(commitGuarded(session, { txCommit }, { projectId: "p1", tx })).resolves.toEqual({ rev: 8 });
    expect(txCommit).toHaveBeenCalledTimes(2);
  });
});
