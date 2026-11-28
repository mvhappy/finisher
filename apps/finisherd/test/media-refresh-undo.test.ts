// `media.refresh {action: undo}` (`fin asset refresh <asset> --undo`; owner, 2026-11-28): a person
// reverts the latest automatic refresh of an asset still in effect, by a revert record of their
// own (`refresh-undo.ts`), which the aftermath takes as that refresh's undo: the refreshed
// fingerprint declined, the vetted row back, the `refresh:<txId>` pins released. Over the real
// engine, probe and vetted record (`support/refresh-harness.ts`).
import type { FinError, Principal } from "@finisher/contracts";
import { MediaCache } from "@finisher/fin-node";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { Effect } from "effect";
import { describe, expect, test, vi } from "vitest";
import { REFRESH_AUTHOR } from "../src/media/refresh.ts";
import { type MediaRefreshAnswer, type MediaRefreshRequest, mediaRefresh } from "../src/media/refresh-rpc.ts";
import { writeEntry } from "./support/media-entry.ts";
import { type S, setup, useRefreshHarness } from "./support/refresh-harness.ts";

useRefreshHarness();

const PERSON: Principal = Object.freeze({ kind: "local", id: "owner", scopes: ["project.write"] as const, projects: "*", branches: "*", human: true }) as unknown as Principal;
const AGENT = { ...PERSON, kind: "agent", id: "01jf00000000000000000sess9", human: false } as unknown as Principal;
const MCP = { ...PERSON, kind: "mcp", id: "m1", human: false } as unknown as Principal;

const deps = (s: S) => ({ ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto });
const undo = (s: S, req: Partial<MediaRefreshRequest> = {}, who: Principal = PERSON) =>
  Effect.runPromise(mediaRefresh(deps(s), who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, action: "undo", author: "owner", ...req })) as Promise<MediaRefreshAnswer>;
const fails = (s: S, req: Partial<MediaRefreshRequest> = {}, who: Principal = PERSON) =>
  Effect.runPromise(Effect.flip(mediaRefresh(deps(s), who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, action: "undo", author: "owner", ...req }))) as Promise<FinError>;

/** The clip rewritten `seconds` long and refreshed on its own. */
async function refreshed(s: S, seconds: number) {
  const was = await s.read();
  s.rewrite({ seconds });
  const [r] = await s.consider();
  if (r === undefined || !("refreshed" in r)) throw new Error(`expected a refresh, got ${JSON.stringify(r)}`);
  return { was, txId: r.refreshed.txId, to: r.refreshed.fingerprint };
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
      expect(await cache.pinsOf(entry)).toEqual([`refresh:${txId}`]);
      const a = await undo(s);
      expect(a.assets).toEqual([{ asset: s.asset, fingerprint: to, to: was.fingerprint, refreshUndone: { refreshTxId: txId, txId: expect.stringMatching(new RegExp(`^refresh-undo-.+\\.${txId}$`)), rev: expect.any(Number) } }]);
      // The old fields and streams back, by a record of the person's (not the refresh's stack).
      expect(await s.read()).toEqual(was);
      const revert = s.commits[s.commits.length - 1]!;
      expect(revert.author).toBe("owner");
      expect(revert.ops).toEqual([expect.objectContaining({ op: "asset.update", id: s.asset, fingerprint: was.fingerprint })]);
      // As an undo of the refresh: declined, the row back, the pins released.
      expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
      expect(s.vetted.get(s.pid, s.asset)?.fingerprint).toBe(was.fingerprint);
      expect(s.after.holds(txId)).toBe(false);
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
    const e = await fails(s);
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

  test("nothing_to_undo_without_a_refresh", async () => {
    const s = await setup();
    const e = await fails(s);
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
    const e = await fails(s);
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
});
