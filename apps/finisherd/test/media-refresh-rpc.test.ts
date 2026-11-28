// `media.refresh` (6E plan Task 28, OD2b, OD2d): a person refreshes a changed original, over the
// real engine, probe and vetted record. A dry run lists what differs and why it would not refresh
// on its own; a real call binds what the person saw (`expect`); a refusal of `asset.update`
// commits nothing and offers relink and keep; agents and MCP clients are refused.
import type { FinError, Principal } from "@finisher/contracts";
import { testHooks } from "@finisher/fin-node";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { refusedToSessions, SESSION_REFUSED_RPCS } from "../src/agent/reach.ts";
import { rmSync } from "node:fs";
import { type MediaRefreshAnswer, type MediaRefreshRequest, mediaRefresh } from "../src/media/refresh-rpc.ts";
import { relinkable } from "../src/media/relink-op.ts";
import { changedLines } from "../src/console/commands/project.ts";
import { type S, setup, useRefreshHarness } from "./support/refresh-harness.ts";

useRefreshHarness();

const PERSON: Principal = Object.freeze({ kind: "local", id: "owner", scopes: ["project.write"] as const, projects: "*", branches: "*", human: true }) as unknown as Principal;
const AGENT = { ...PERSON, kind: "agent", id: "01jf00000000000000000sess9", human: false } as unknown as Principal;
const MCP = { ...PERSON, kind: "mcp", id: "m1", human: false } as unknown as Principal;

const call = (s: S, req: Partial<MediaRefreshRequest>, who: Principal = PERSON) =>
  Effect.runPromise(mediaRefresh({ ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto }, who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, ...req })) as Promise<MediaRefreshAnswer>;
const fails = (s: S, req: Partial<MediaRefreshRequest>, who: Principal = PERSON) =>
  Effect.runPromise(Effect.flip(mediaRefresh({ ...s.deps, vetted: s.vetted, declined: s.declined, auto: s.auto }, who, undefined, { projectId: s.pid, branch: "main", asset: s.asset, ...req }))) as Promise<FinError>;

/** The dry run's one answer. */
async function dry(s: S, req: Partial<MediaRefreshRequest> = {}) {
  const a = await call(s, { dryRun: true, ...req });
  expect(a.dryRun).toBe(true);
  return a.assets[0]!;
}

describe("media.refresh (6E Task 28)", () => {
  test("refresh_dry_run_lists_differences", async () => {
    const s = await setup();
    const was = await s.snapshot();
    s.rewrite({ seconds: 5, sampleRate: 44_100 });
    const a = await dry(s);
    expect(a).toMatchObject({ asset: s.asset, fingerprint: was.project.assets[s.asset]!.fingerprint, auto: false });
    // What differs, each side as text (the output conventions: one type per key).
    expect(a.differs).toEqual([
      { what: "duration", from: "4", to: "5" },
      { what: "sampleRate", from: "48000", to: "44100" },
    ]);
    expect(a.holds).toEqual([{ reason: "audioRateChanged", from: "48000", to: "44100" }]);
    expect(a.to).toMatch(/^fp2:/);
    // Nothing written.
    expect((await s.snapshot()).rev).toBe(was.rev);
  }, 60_000);

  test("a dry run of a file that would refresh on its own says so", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    expect(await dry(s)).toMatchObject({ auto: true, holds: [] });
  }, 60_000);

  test("refresh_all_commits_each (a person takes what Task 27 would not)", async () => {
    const s = await setup({ vet: false });
    s.rewrite({ seconds: 5, sampleRate: 44_100 });
    const listed = await call(s, { asset: undefined, all: true, dryRun: true });
    expect(listed.assets.map((a) => a.asset)).toEqual([s.asset]);
    expect(listed.assets[0]!.holds).toEqual(expect.arrayContaining([{ reason: "noVettedRow" }]));
    const to = listed.assets[0]!.to!;
    const done = await call(s, { asset: undefined, all: true, expect: [{ asset: s.asset, fingerprint: to }] });
    expect(done.assets).toEqual([expect.objectContaining({ asset: s.asset, to, refreshed: expect.objectContaining({ txId: expect.any(String) }) })]);
    const now = await s.read();
    expect(now.fingerprint).toBe(to);
    expect(s.commits[0]!.author).toBe("local:owner");
    // The person confirmed the file the server probed for them: it is vetted now.
    expect(s.vetted.get(s.pid, s.asset)).toMatchObject({ fingerprint: to, how: "refresh", by: "person" });
    // Nothing is changed any more.
    expect((await call(s, { asset: undefined, all: true, dryRun: true })).assets).toEqual([]);
    // A real `all` refreshes what was confirmed: with nothing confirmed, nothing.
    s.rewrite({ seconds: 6 });
    expect((await call(s, { asset: undefined, all: true, expect: [] })).assets).toEqual([]);
    expect(s.commits).toHaveLength(1);
  }, 60_000);

  test("agent_refresh_refused_with_fix", async () => {
    const s = await setup();
    const e = await fails(s, { dryRun: true }, AGENT);
    expect(e).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "agentSession" } });
    expect(e.fix).toContain("fin asset refresh");
    expect(SESSION_REFUSED_RPCS.has("media.refresh")).toBe(true);
  }, 60_000);

  test("mcp_refresh_refused", async () => {
    const s = await setup();
    expect(await fails(s, { dryRun: true }, MCP)).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "agentSession", principal: "mcp" } });
  }, 60_000);

  test("expect_binds_what_was_seen", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    const seen = (await dry(s)).to!;
    s.rewrite({ seconds: 6 });
    const before = await s.snapshot();
    expect(await fails(s, { expect: [{ asset: s.asset, fingerprint: seen }] })).toMatchObject({ code: "INVALID_REQUEST", details: { field: "expect", reason: "changed", asset: s.asset } });
    expect(await fails(s, {})).toMatchObject({ code: "INVALID_REQUEST", details: { field: "expect", reason: "missing" } });
    expect((await s.snapshot()).rev).toBe(before.rev);
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("frame_rate_change_notice_offers_relink_and_keep", async () => {
    const s = await setup();
    s.rewrite({ fps: 30 });
    const a = await dry(s);
    expect(a.auto).toBe(false);
    // `relink` joins once `item.relink` lands (OD2d).
    expect(a.refusal).toEqual({ code: "ASSET_UPDATE_INVALID", reason: "frameRateChanged", notice: "the frame rate changed 25 → 30", actions: ["relink", "keep"], from: "25", to: "30" });
  }, 60_000);

  test("too_short_notice_names_the_clips", async () => {
    const s = await setup({ uses: "3" });
    s.rewrite({ seconds: 2 });
    const a = await dry(s);
    const items = a.refusal!.items!;
    expect(a.refusal).toMatchObject({ reason: "tooShort", needed: "3", got: "2" });
    expect(items).toHaveLength(1);
    expect(a.refusal!.notice).toBe(`the new file is too short for clip ${items[0]}`);
  }, 60_000);

  test("nothing_changes_until_clicked", async () => {
    const s = await setup();
    s.rewrite({ fps: 30 });
    const before = await s.snapshot();
    const to = (await dry(s)).to!;
    const a = await call(s, { expect: [{ asset: s.asset, fingerprint: to }] });
    expect(a.assets[0]).toMatchObject({ refusal: { reason: "frameRateChanged" } });
    expect(await s.snapshot()).toEqual(before);
  }, 60_000);

  test("keep_declines_the_fingerprint_once", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    const to = (await dry(s)).to!;
    const kept = await call(s, { action: "keep", expect: [{ asset: s.asset, fingerprint: to }] });
    expect(kept.assets).toEqual([expect.objectContaining({ asset: s.asset, to, kept: true })]);
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    // Kept again: declined once.
    await call(s, { action: "keep", expect: [{ asset: s.asset, fingerprint: to }] });
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    // Never refreshed to on its own, and the notice is not repeated: not listed, not offered.
    expect(await s.consider()).toEqual([{ asset: s.asset, declined: true }]);
    expect(s.auto.listed(s.pid)).toEqual([]);
    expect((await call(s, { asset: undefined, all: true, dryRun: true })).assets).toEqual([]);
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("keep is a decision, not a dry run (review B1)", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    expect(await fails(s, { action: "keep", dryRun: true })).toMatchObject({ code: "INVALID_REQUEST", details: { field: "action", reason: "dryRun" } });
    expect(s.declined.list(s.pid, s.asset)).toEqual([]);
  }, 60_000);

  test("a keep is remembered for an asset with no vetted row too (owner, 2026-11-27: declined_files)", async () => {
    const s = await setup({ vet: false });
    s.rewrite({ seconds: 5 });
    const to = (await dry(s)).to!;
    const a = await call(s, { action: "keep", expect: [{ asset: s.asset, fingerprint: to }] });
    expect(a.assets).toEqual([{ asset: s.asset, fingerprint: expect.any(String), to, kept: true }]);
    expect(s.declined.list(s.pid, s.asset)).toEqual([to]);
    // Not offered again, by --all or the background refresh.
    expect((await call(s, { asset: undefined, all: true, dryRun: true })).assets).toEqual([]);
    expect(await s.consider()).toEqual([{ asset: s.asset, declined: true }]);
    // Removing the asset forgets it.
    s.declined.recorded(s.pid, { diff: { changes: [{ kind: "asset", id: s.asset, change: "removed" }] } } as never);
    expect(s.declined.list(s.pid, s.asset)).toEqual([]);
  }, 60_000);

  test("only a person confirms: a plugin is refused too (review S2)", async () => {
    const s = await setup();
    const plugin = { ...PERSON, kind: "plugin", id: "@pub/x", human: false } as unknown as Principal;
    expect(await fails(s, { dryRun: true }, plugin)).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "notAPerson" } });
  }, 60_000);

  test("expect: a file that is gone is changed; one that changes during the call is answered changed", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    const to = (await dry(s)).to!;
    // Changed after the check and before the probe: nothing committed for it.
    s.setOnSnapshot((n) => {
      if (n === 2) s.rewrite({ seconds: 6 });
    });
    const a = await call(s, { expect: [{ asset: s.asset, fingerprint: to }] });
    expect(a.assets).toEqual([expect.objectContaining({ asset: s.asset, changed: true })]);
    expect(s.commits).toHaveLength(0);
    s.setOnSnapshot(undefined);
    rmSync(s.clip);
    expect(await fails(s, { expect: [{ asset: s.asset, fingerprint: to }] })).toMatchObject({ code: "INVALID_REQUEST", details: { field: "expect", reason: "changed" } });
  }, 60_000);

  test("one asset that fails is named, not the whole call (review S1)", async () => {
    const s = await setup();
    s.rewrite({ seconds: 5 });
    const to = (await dry(s)).to!;
    // Gone after the check, before its probe.
    s.setOnSnapshot((n) => {
      if (n === 2) rmSync(s.clip);
    });
    const a = await call(s, { expect: [{ asset: s.asset, fingerprint: to }] });
    expect(a.assets).toEqual([{ asset: s.asset, fingerprint: expect.any(String), error: expect.objectContaining({ code: expect.any(String), message: expect.any(String) }) }]);
  }, 60_000);

  test("an agent session's call is refused with the fix to ask a person", () => {
    expect(refusedToSessions("media.refresh")).toMatchObject({ code: "SCOPE_DENIED", details: { reason: "agentSession" }, fix: "ask a person to run `fin asset refresh <asset>` (or `--all`)" });
  }, 60_000);

  test("relink_imports_and_repoints_keeping_ids_and_effects (OD2d)", async () => {
    // The new file is refused by asset.update (another frame rate): import it as a new asset and relink.
    const s = await setup();
    s.rewrite({ fps: 30 });
    const before = await s.snapshot();
    const dryRun = await dry(s);
    expect(dryRun.refusal?.actions).toEqual(["relink", "keep"]);
    const itemsBefore = JSON.stringify((before.project as unknown as { timelines: unknown }).timelines);
    const a = await call(s, { action: "relink", expect: [{ asset: s.asset, fingerprint: dryRun.to! }] });
    const one = a.assets[0]!;
    expect(one).toMatchObject({ asset: s.asset, to: dryRun.to, relinkedTo: { asset: expect.any(String), txId: expect.any(String), items: [expect.any(String)] } });
    const fresh = one.relinkedTo!.asset;
    // One commit: the new asset, and every item that showed the old one now shows it, its id kept.
    expect(s.commits).toHaveLength(1);
    expect(s.commits[0]!.ops.map((o) => o.op)).toEqual(["asset.add", "item.relink"]);
    const after = await s.snapshot();
    expect(after.project.assets[fresh]).toMatchObject({ fingerprint: dryRun.to, location: before.project.assets[s.asset]!.location });
    expect(after.project.assets[s.asset]).toEqual(before.project.assets[s.asset]);
    const timelines = JSON.stringify((after.project as unknown as { timelines: unknown }).timelines);
    expect(timelines).toBe(itemsBefore.replaceAll(`"asset":"${s.asset}"`, `"asset":"${fresh}"`));
    // The new asset sits in the old one's bin, and the old asset is not offered again.
    expect((after.project.assets[fresh] as { bin?: unknown }).bin).toEqual((before.project.assets[s.asset] as { bin?: unknown }).bin);
    expect(s.declined.list(s.pid, s.asset)).toEqual([dryRun.to]);
    expect((await call(s, { asset: undefined, all: true, dryRun: true })).assets).toEqual([]);
    // The person confirmed the file: the new asset is vetted; undo restores both.
    expect(s.vetted.get(s.pid, fresh)).toMatchObject({ fingerprint: dryRun.to, by: "person" });
    await s.engine.undo(JSON.stringify({ txId: "u1", author: "test", branch: "main" }));
    const undone = await s.snapshot();
    expect(undone.project.assets[fresh]).toBeUndefined();
    expect(JSON.stringify((undone.project as unknown as { timelines: unknown }).timelines)).toBe(itemsBefore);
  }, 60_000);

  test("relink is offered only for a file's content, and only when every use repoints (re-check B1)", () => {
    const clip = (asset: string) => ({ id: "c1", kind: "clip", asset });
    const at = (items: unknown[]) => ({ assets: { a1: { kind: "media" } }, timelines: [{ tracks: [{ items }] }] });
    expect(relinkable(at([clip("a1")]), "a1", "media")).toBe(true);
    // A LUT effect, a matte, a graphic's slot or no item at all: not relinkable.
    expect(relinkable(at([{ ...clip("a2"), effects: [{ params: { lut: { asset: "a1" } } }] }]), "a1", "media")).toBe(false);
    expect(relinkable(at([clip("a1"), { id: "c2", kind: "clip", asset: "a3", masks: [{ matte: "a1" }] }]), "a1", "media")).toBe(false);
    expect(relinkable(at([{ id: "g1", kind: "graphic", asset: "a1" }]), "a1", "lottieTemplate")).toBe(false);
    expect(relinkable(at([]), "a1", "media")).toBe(false);
    expect(relinkable(at([clip("a1")]), "a1", "font")).toBe(false);
  });

  test("a refusal of a template or a kind change offers keep alone", async () => {
    const s = await setup();
    testHooks!.writeFixture("png", s.clip);
    const a = await dry(s);
    expect(a.refusal).toMatchObject({ reason: "kindChanged", actions: ["keep"] });
    // Sent anyway, the relink commits nothing: fin-core refuses another kind for the item.
    const r = await call(s, { action: "relink", expect: [{ asset: s.asset, fingerprint: a.to! }] });
    expect(r.assets[0]).toMatchObject({ asset: s.asset, error: { code: expect.any(String) } });
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("relink binds what was seen and refuses a dry run", async () => {
    const s = await setup();
    s.rewrite({ fps: 30 });
    const seen = (await dry(s)).to!;
    expect(await fails(s, { action: "relink", dryRun: true })).toMatchObject({ code: "INVALID_REQUEST", details: { field: "action", reason: "dryRun" } });
    s.rewrite({ fps: 30, seconds: 6 });
    expect(await fails(s, { action: "relink", expect: [{ asset: s.asset, fingerprint: seen }] })).toMatchObject({ code: "INVALID_REQUEST", details: { field: "expect", reason: "changed" } });
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("a relink that cannot repoint every item commits nothing and says why", async () => {
    // The video track's clip needs a video stream; the new file has none.
    const s = await setup();
    testHooks!.writeFixture("m4a", s.clip);
    const seen = (await dry(s)).to!;
    const a = await call(s, { action: "relink", expect: [{ asset: s.asset, fingerprint: seen }] });
    expect(a.assets[0]).toMatchObject({ asset: s.asset, error: { code: "TRACK_KIND_MISMATCH" } });
    expect(s.commits).toHaveLength(0);
  }, 60_000);

  test("an unchanged file is answered unchanged, and an unknown asset or no asset is refused", async () => {
    const s = await setup();
    expect(await dry(s)).toEqual({ asset: s.asset, fingerprint: (await s.read()).fingerprint, unchanged: true });
    expect(await fails(s, { asset: "nope", dryRun: true })).toMatchObject({ code: "ASSET_NOT_FOUND" });
    expect(await fails(s, { asset: undefined, dryRun: true })).toMatchObject({ code: "INVALID_REQUEST", details: { field: "asset", reason: "missing" } });
  }, 60_000);
});

describe("the console's listing at project open", () => {
  test("each changed original with what differs and what refreshing it takes", () => {
    expect(changedLines(undefined)).toEqual([]);
    expect(changedLines({ assets: [] })).toEqual([]);
    expect(
      changedLines({
        assets: [
          { asset: "a1", differs: [{ what: "duration", from: "4", to: "5" }], auto: true },
          { asset: "a2", differs: [{ what: "frameRate", from: "25", to: "30" }], auto: false, refusal: { notice: "the frame rate changed 25 → 30" } },
          { asset: "a3", auto: false },
        ],
      }),
    ).toEqual([
      "3 original(s) changed on disk:",
      "  a1: duration 4 → 5 (refreshes on its own)",
      "  a2: frameRate 25 → 30 (the frame rate changed 25 → 30: fin asset refresh a2 --relink or --keep)",
      "  a3: its content (fin asset refresh a3)",
    ]);
  });
});
