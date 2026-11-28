// `media.refresh {action: undo}` (`fin asset refresh <asset> --undo`; owner, 2026-11-28): a person
// reverts the latest automatic refresh of an asset still in effect, by a revert record of their
// own (`refresh-undo.ts`), which the aftermath takes as that refresh's undo: the refreshed
// fingerprint declined, the vetted row back, the `refresh:<branch>:<key>` pins released. Over the real
// engine, probe and vetted record (`support/refresh-harness.ts`).
import type { FinError, Principal } from "@finisher/contracts";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { blake3Hex, MediaCache, probe } from "@finisher/fin-node";
import { mkdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { Effect } from "effect";
import { describe, expect, test, vi } from "vitest";
import { REFRESH_AUTHOR } from "../src/media/refresh.ts";
import { holderOf } from "../src/media/refresh-after.ts";
import { reservedTxId, serverRevert } from "../src/media/refresh-revert.ts";
import { type MediaRefreshAnswer, type MediaRefreshRequest, mediaRefresh } from "../src/media/refresh-rpc.ts";
import { writeEntry } from "./support/media-entry.ts";
import { type S, setup, tx, useRefreshHarness } from "./support/refresh-harness.ts";

useRefreshHarness();

const PERSON: Principal = Object.freeze({ kind: "local", id: "owner", scopes: ["project.write"] as const, projects: "*", branches: "*", human: true }) as unknown as Principal;
const AGENT = { ...PERSON, kind: "agent", id: "01jf00000000000000000sess9", human: false } as unknown as Principal;
const MCP = { ...PERSON, kind: "mcp", id: "m1", human: false } as unknown as Principal;

const deps = (s: S) => ({ ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto });
const call = (s: S, req: Partial<MediaRefreshRequest> = {}, who: Principal = PERSON) =>
  Effect.runPromise(mediaRefresh(deps(s), who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, action: "undo", author: "owner", ...req })) as Promise<MediaRefreshAnswer>;
/** As the CLI: the dry run, then the real call binding what it showed (the record's fingerprint and the refresh). */
async function undo(s: S, req: Partial<MediaRefreshRequest> = {}, who: Principal = PERSON): Promise<MediaRefreshAnswer> {
  if (req.dryRun === true || req.expect !== undefined) return call(s, req, who);
  const [seen] = (await call(s, { ...req, dryRun: true }, who)).assets;
  return call(s, { ...req, expect: [{ asset: s.asset, fingerprint: seen!.fingerprint, refreshTxId: seen!.refreshUndone!.refreshTxId }] }, who);
}
const fails = (s: S, req: Partial<MediaRefreshRequest> = {}, who: Principal = PERSON) =>
  Effect.runPromise(Effect.flip(mediaRefresh(deps(s), who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, action: "undo", author: "owner", ...req }))) as Promise<FinError>;
/** A real call confirming the record's fingerprint now (what a dry run that failed could not list). */
const failsSeen = async (s: S) => fails(s, { expect: [{ asset: s.asset, fingerprint: (await s.read()).fingerprint }] });

/** The clip rewritten `seconds` long and refreshed on its own. */
async function refreshed(s: S, seconds: number) {
  const was = await s.read();
  s.rewrite({ seconds });
  const [r] = await s.consider();
  if (r === undefined || !("refreshed" in r)) throw new Error(`expected a refresh, got ${JSON.stringify(r)}`);
  return { was, txId: r.refreshed.txId, to: r.refreshed.fingerprint };
}

/** A commit straight to the engine (past the commit gate), told to the aftermath as `onCommitted` would. */
async function commits(s: S, txId: string, ops: unknown[], author = "test") {
  const head = await s.snapshot();
  const done = JSON.parse(await s.engine.commit(JSON.stringify({ ...JSON.parse(tx(txId, head.rev, ops)), author })));
  s.after.committed(s.pid, done);
  return done;
}

describe("fin asset refresh --undo (owner, 2026-11-28)", () => {
  test("undo_reverts_the_latest_refresh_as_the_person", async () => {
    const s = await setup();
    const cache = await MediaCache.open(s.serverData);
    try {
      s.useCache(cache);
      const old = (await s.read()).fingerprint;
      const out = join(s.base, "job-out");
      mkdirSync(out);
      const entry = writeEntry(out, old, { "p.bin": "old" });
      await cache.commit(out, entry, []);
      const { was, txId, to } = await refreshed(s, 5);
      expect(await cache.pinsOf(entry)).toEqual([holderOf(s.pid, "main", txId)]);
      const a = await undo(s);
      expect(a.assets).toEqual([{ asset: s.asset, fingerprint: to, to: was.fingerprint, refreshUndone: { refreshTxId: txId, txId: expect.stringMatching(new RegExp(`^refresh-undo-[^.]+\\.${s.asset}\\.${txId}$`)), rev: expect.any(Number) } }]);
      // The old fields and streams back, by a record of the person's (not the refresh's stack).
      expect(await s.read()).toEqual(was);
      const revert = s.commits[s.commits.length - 1]!;
      expect(revert.author).toBe("owner");
      expect(revert.ops).toEqual([expect.objectContaining({ op: "asset.update", id: s.asset, fingerprint: was.fingerprint })]);
      // As an undo of the refresh: declined, the row back, the pins released.
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      expect(s.after.holds(s.pid, txId)).toBe(false);
      await vi.waitFor(async () => expect(await cache.pinsOf(entry)).toEqual([]));
      expect(await s.consider()).toEqual([{ asset: s.asset, declined: true }]);
    } finally {
      await cache.close();
    }
  }, 60_000);

  test("a_second_undo_goes_one_refresh_further_back_then_there_is_nothing", async () => {
    const s = await setup();
    const first = await refreshed(s, 5);
    const second = await refreshed(s, 6);
    expect((await undo(s)).assets[0]?.refreshUndone?.refreshTxId).toBe(second.txId);
    expect((await s.read()).fingerprint).toBe(second.was.fingerprint);
    expect((await undo(s)).assets[0]?.refreshUndone?.refreshTxId).toBe(first.txId);
    expect(await s.read()).toEqual(first.was);
    expect([...s.declined.list(s.pid, s.asset)].sort()).toEqual([first.to, second.to].sort());
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(first.was.fingerprint);
    const e = await failsSeen(s);
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "action", reason: "nothingToUndo" })]);
  }, 60_000);

  test("undo_skips_a_refresh_undone_on_its_own_stack", async () => {
    const s = await setup();
    const first = await refreshed(s, 5);
    await refreshed(s, 6);
    await s.history("undo", { txId: "u1", author: "test", stack: REFRESH_AUTHOR });
    expect((await undo(s)).assets[0]?.refreshUndone?.refreshTxId).toBe(first.txId);
    expect((await s.read()).fingerprint).toBe(first.was.fingerprint);
  }, 60_000);

  test("a_real_undo_binds_what_the_dry_run_showed", async () => {
    const s = await setup();
    const first = await refreshed(s, 5);
    const [seen] = (await undo(s, { dryRun: true })).assets;
    const rev = (await s.snapshot()).rev;
    // No `expect`: refused, nothing written.
    const e = await fails(s);
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "expect", reason: "missing" })]);
    // Another refresh since the dry run (the file changed again): the one shown is no longer the latest.
    const second = await refreshed(s, 6);
    const moved = await fails(s, { expect: [{ asset: s.asset, fingerprint: second.to, refreshTxId: seen!.refreshUndone!.refreshTxId }] });
    expect([moved.code, moved.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "expect", reason: "changed", txId: second.txId, expected: first.txId })]);
    expect((await s.snapshot()).rev).toBe(rev + 1);
  }, 60_000);

  // Review 5, must-fix 2: a busy or lost database is the server's error, not nothing to undo; only
  // a log with a gap (a database to rebuild) is.
  test("a_db_error_is_the_servers_and_only_a_gap_is_nothing_to_undo", async () => {
    const s = await setup();
    await refreshed(s, 5);
    const r = s.deps.registry as unknown as { assetLog: unknown };
    r.assetLog = () => Effect.fail({ code: "DB_ERROR", message: "database is locked", details: {} });
    const busy = await fails(s, { dryRun: true });
    expect([busy.code, busy.message]).toEqual(["DB_ERROR", "database is locked"]);
    r.assetLog = () => Effect.fail({ code: "DB_ERROR", message: 'branch "main" has no record at seq 3, which its lineage needs', details: { branch: "main", seq: 3, found: 4 } });
    const gap = await fails(s, { dryRun: true });
    expect([gap.code, gap.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "action", reason: "nothingToUndo" })]);
  }, 60_000);

  test("nothing_to_undo_without_a_refresh", async () => {
    const s = await setup();
    const e = await failsSeen(s);
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "action", reason: "nothingToUndo", asset: s.asset })]);
  }, 60_000);

  test("undo_refused_when_the_asset_changed_since", async () => {
    const s = await setup();
    const { txId } = await refreshed(s, 5);
    // A person's own refresh moved the asset on since.
    s.rewrite({ seconds: 6 });
    const seen = await Effect.runPromise(mediaRefresh(deps(s), PERSON, undefined, { projectId: s.pid, branch: "main", asset: s.asset, dryRun: true }));
    await Effect.runPromise(mediaRefresh(deps(s), PERSON, undefined, { projectId: s.pid, branch: "main", asset: s.asset, expect: [{ asset: s.asset, fingerprint: seen.assets[0]!.to! }], author: "owner" }));
    const rev = (await s.snapshot()).rev;
    const e = await failsSeen(s);
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "asset", reason: "changed", txId })]);
    expect((await s.snapshot()).rev).toBe(rev);
  }, 60_000);

  test("undo_dry_run_lists_what_it_would_undo", async () => {
    const s = await setup();
    const { was, txId, to } = await refreshed(s, 5);
    const rev = (await s.snapshot()).rev;
    const a = await undo(s, { dryRun: true });
    expect(a).toEqual({ dryRun: true, assets: [{ asset: s.asset, fingerprint: to, to: was.fingerprint, refreshUndone: { refreshTxId: txId } }] });
    expect((await s.snapshot()).rev).toBe(rev);
    expect(s.declined.list(s.pid, s.asset)).toEqual([]);
  }, 60_000);

  test("undo_is_a_persons_and_names_one_asset", async () => {
    const s = await setup();
    await refreshed(s, 5);
    for (const who of [AGENT, MCP]) expect((await fails(s, {}, who)).code).toBe("SCOPE_DENIED");
    const e = await fails(s, { asset: undefined, all: true });
    expect([e.code, e.details]).toEqual(["INVALID_REQUEST", expect.objectContaining({ field: "asset", reason: "missing" })]);
  }, 60_000);

  test("a_revert_txid_the_server_did_not_mint_is_refused", () => {
    // Only the server writes a revert (`refresh-undo-<x>.<asset>.<txId>`): any other request under it, a
    // commit (a client's, a reprobe's, a plugin's) or a history write, is refused by the registry.
    const forged = { txId: "refresh-undo-z.a1.t-refresh", author: "owner", branch: "main", baseRev: 2, schemaVersion: SCHEMA_VERSION, ops: [] };
    for (const request of [forged, { ...forged }, { txId: forged.txId, author: "owner", branch: "main" }]) {
      const e = reservedTxId(request);
      expect([e?.code, e?.details]).toEqual(["INVALID_OP", expect.objectContaining({ field: "txId", reason: "reserved" })]);
    }
    // The server's own revert (`refresh-undo.ts`) passes; any other txId does.
    expect(reservedTxId(serverRevert({ ...forged }))).toBeUndefined();
    expect(reservedTxId({ ...forged, txId: "01refresh" })).toBeUndefined();
  });

  test("a_forged_revert_neither_declines_nor_unpins", async () => {
    const s = await setup();
    const { txId, to } = await refreshed(s, 5);
    // An agent's harmless edit under a revert's txId, past the gate: not a person's revert.
    const timeline = ((await s.snapshot()) as unknown as { project: { timelines: Array<{ id: string }> } }).project.timelines[0]!.id;
    await commits(s, `refresh-undo-z.${s.asset}.${txId}`, [{ op: "track.add", id: "$t", timeline, kind: "video" }], "agent:editor:s1");
    expect(s.after.holds(s.pid, txId)).toBe(true);
    expect(s.declined.list(s.pid, s.asset)).toEqual([]);
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
    // Nor does `--undo` take the refresh for reverted.
    expect((await undo(s)).assets[0]?.refreshUndone?.refreshTxId).toBe(txId);
  }, 60_000);

  test("a_persons_reprobe_under_a_revert_txid_is_no_revert", async () => {
    const s = await setup();
    const { txId, to } = await refreshed(s, 5);
    // A person's `asset.reprobe` under a revert's txId, past the registry: a revert is one `asset.update`.
    const p = JSON.parse(await probe(s.clip)) as { video: unknown; audio: unknown };
    await commits(s, `refresh-undo-z.${s.asset}.${txId}`, [{ op: "asset.reprobe", asset: s.asset, video: p.video, audio: p.audio }], "owner");
    expect(s.after.holds(s.pid, txId)).toBe(true);
    expect(s.declined.list(s.pid, s.asset)).toEqual([]);
    expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(to);
    expect((await undo(s)).assets[0]?.refreshUndone?.refreshTxId).toBe(txId);
  }, 60_000);

  test("undo_after_its_revert_was_undone_redone_and_undone_again", async () => {
    const s = await setup();
    const { was, txId, to } = await refreshed(s, 5);
    await undo(s);
    // The person's own undo (the refresh back), redo (reverted again) and undo (back again).
    await s.history("undo", { txId: "v1", author: "owner" });
    await s.history("redo", { txId: "w1", author: "owner" });
    await s.history("undo", { txId: "x1", author: "owner" });
    expect((await s.read()).fingerprint).toBe(to);
    expect((await undo(s)).assets[0]?.refreshUndone?.refreshTxId).toBe(txId);
    expect(await s.read()).toEqual(was);
  }, 60_000);

  test("undo_keeps_a_hash_set_after_the_asset_was_added", async () => {
    const s = await setup();
    const added = await s.read();
    const contentHash = `blake3:${blake3Hex(readFileSync(s.clip))}`;
    await commits(s, "t-hash", [{ op: "asset.hash", id: s.asset, fingerprint: added.fingerprint, contentHash }], "system:hash");
    const { was } = await refreshed(s, 5);
    expect((was as { contentHash?: string }).contentHash).toBe(contentHash);
    await undo(s);
    expect(await s.read()).toEqual(was);
  }, 60_000);

  test("undo_keeps_the_streams_a_reprobe_set", async () => {
    // Added without its audio (as before a probe knew it), then reprobed: the audio is the asset's.
    const s = await setup({ recorded: ({ audio: _, ...p }) => p });
    const p = JSON.parse(await probe(s.clip)) as { video: unknown; audio: unknown };
    await commits(s, "t-reprobe", [{ op: "asset.reprobe", asset: s.asset, video: p.video, audio: p.audio }], "system:reprobe");
    const { was } = await refreshed(s, 5);
    expect((was as { audio?: unknown }).audio).toBeDefined();
    await undo(s);
    expect(await s.read()).toEqual(was);
  }, 60_000);
});
