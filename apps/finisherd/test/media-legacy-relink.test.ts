// Converting `legacy` assets (arch D40, plan arch-schema9 Task 15, test 15.1) at open and by
// `asset.relink`, over a registry that holds a schema-8 layout-2 project as the step to 9 left
// it: each asset's schema-8 path as a `legacy` location, its `fp1` fingerprint. The model's half
// (the update applies from a client, its undo restores `legacy` by an internal apply) is
// `crates/fin-core/tests/ops_asset_location.rs` `converting_a_legacy_asset_and_its_undo`.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { open } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, relative, sep } from "node:path";
import { blake3Hex } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { finError } from "../src/errors.ts";
import { sampledFingerprintOf } from "../src/media/asset-url.ts";
import { HASH_AUTHOR } from "../src/media/hash-fill.ts";
import { LegacyRelink, RELINK_HASH_MAX } from "../src/media/legacy-relink.ts";

let work: string;
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "fin-legacy-relink-"));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

const FOLDER = "01jf0000000000000000000ou1";

async function fp(path: string, tag: "fp1" | "fp2"): Promise<string> {
  const fh = await open(path, "r");
  try {
    const s = await fh.stat({ bigint: true });
    return await sampledFingerprintOf(fh, s.size, s.mtimeNs, tag);
  } finally {
    await fh.close();
  }
}

type Asset = Record<string, unknown> & { location: { root: { kind: string; id?: string }; path: string }; fingerprint: string; contentHash?: string };

/** A layout-2 project made at schema 8 and opened at 9: four `legacy` assets. */
async function setup(readOnly = false) {
  const base = mkdtempSync(join(work, "case-"));
  const dir = join(base, "p");
  const outside = join(base, "shoot");
  mkdirSync(join(dir, "footage"), { recursive: true });
  mkdirSync(outside, { recursive: true });
  const write = (path: string, seed: number) => writeFileSync(path, Buffer.alloc(300 * 1024, seed));
  const inProject = join(dir, "footage", "a.wav");
  const elsewhere = join(outside, "b.wav");
  const gone = join(outside, "c.wav");
  const touched = join(outside, "d.wav");
  for (const [p, s] of [[inProject, 1], [elsewhere, 2], [gone, 3], [touched, 4]] as const) write(p, s);
  const legacy = async (path: string, stored: string): Promise<Asset> => ({ kind: "media", location: { root: { kind: "legacy" }, path: stored }, fingerprint: await fp(path, "fp1"), duration: "10", audio: { sampleRate: 48000, channels: 2 } });
  // a1: relative to the project folder, as schema 8 stored a file inside it; the others absolute.
  const assets: Record<string, Asset> = {
    a1: await legacy(inProject, relative(dir, inProject)),
    a2: await legacy(elsewhere, elsewhere),
    a3: await legacy(gone, gone),
    a4: await legacy(touched, touched),
  };
  rmSync(gone);
  // Its bytes as they were, its mtime moved: `fp1` no longer matches (6E's refresh owns it).
  utimesSync(touched, new Date(), new Date(Date.now() + 60_000));
  const commits: Array<{ author: string; branch: string; ops: Array<Record<string, unknown>> }> = [];
  let rev = 4;
  /** Branches the store answers CATCHING_UP for (status `SEED_DIFFERS` `details.readOnly`, #578). */
  const state: { catchingUp?: string[] | undefined; mainState?: string | undefined; mergedInStore?: boolean | undefined; mainReadOnly?: string | undefined } = {};
  /** Each runs once, before the next snapshot or commit: another writer's edit landing then. */
  const hooks: { beforeSnapshot?: (() => void) | undefined; beforeCommit?: (() => void) | undefined } = {};
  const apply = (ops: Array<Record<string, unknown>>) => {
    for (const op of ops) {
      const { op: _o, id, ...rest } = op;
      assets[id as string] = { ...assets[id as string]!, ...(rest as object) } as Asset;
    }
    rev += 1;
  };
  const registry = {
    snapshot: () => {
      const h = hooks.beforeSnapshot;
      hooks.beforeSnapshot = undefined;
      h?.();
      return Effect.succeed({ rev, project: { schemaVersion: 9, assets: structuredClone(assets) } });
    },
    commit: (_: string, t: unknown, _g?: unknown, meta?: { expectRev?: number; activeOnly?: boolean }) => {
      const tx = t as { author: string; branch: string; ops: Array<Record<string, unknown>> };
      const h = hooks.beforeCommit;
      hooks.beforeCommit = undefined;
      h?.();
      if (meta?.expectRev !== undefined && meta.expectRev !== rev) return Effect.fail(finError("CONFLICT", "head moved", { reason: "headMoved", expected: meta.expectRev, head: rev }));
      // The store's guard (#639): a merge landed after the branch list was read.
      if (meta?.activeOnly === true && state.mergedInStore === true) return Effect.fail(finError("CONFLICT", "branch merged", { reason: "branchMerged", branch: tx.branch }));
      commits.push(tx);
      apply(tx.ops);
      return Effect.succeed({ rev, tx: { txId: `t${rev}` } });
    },
    dirOf: () => dir,
    rootsOf: () => ({ project: dir, libraries: {}, folders: { [FOLDER]: outside } }),
    status: () =>
      Effect.succeed({
        ...(readOnly ? { readOnly: { reason: "oldLayout", fix: "open a copy" } } : {}),
        // `main`'s own reason (its lease held elsewhere, U2 stage 3): `branches[].readOnly`.
        branches: state.mainReadOnly === undefined ? [] : [{ branch: "main", readOnly: { reason: state.mainReadOnly, scope: "main", fix: `fix of ${state.mainReadOnly}` } }],
        warnings: state.catchingUp === undefined ? [] : [{ code: "SEED_DIFFERS", message: "", details: { readOnly: state.catchingUp } }],
      }),
    branches: () => Effect.succeed({ branches: [{ id: "main", state: state.mainState ?? "active" }] }),
  } as never;
  const locate = async (_p: string, path: string) =>
    // The host's separator: on Windows the paths carry `\` (#707).
    path.startsWith(`${dir}${sep}`) ? { root: { kind: "project" as const }, path: relative(dir, path).replaceAll(sep, "/") } : { root: { kind: "folder" as const, id: FOLDER }, path: relative(outside, path).replaceAll(sep, "/") };
  const relink = new LegacyRelink({ registry, locate });
  return { relink, assets, commits, inProject, elsewhere, dir, hooks, apply, state };
}

describe("legacy assets (Task 15)", () => {
  test("open converts the found assets, one tx each by the system author; the missing and the changed stay legacy", async () => {
    const { relink, assets, commits, inProject, elsewhere } = await setup();
    await relink.atOpen("p");
    expect(commits).toHaveLength(2);
    expect(commits.every((c) => c.author === HASH_AUTHOR && c.branch === "main" && c.ops.length === 1 && c.ops[0]!.op === "asset.update")).toBe(true);
    expect(assets.a1!.location).toEqual({ root: { kind: "project" }, path: "footage/a.wav" });
    expect(assets.a1!.fingerprint).toBe(await fp(inProject, "fp2"));
    expect(assets.a1!.contentHash).toBe(`blake3:${blake3Hex(readFileSync(inProject))}`);
    expect(assets.a2!.location).toEqual({ root: { kind: "folder", id: FOLDER }, path: "b.wav" });
    expect(assets.a2!.fingerprint).toBe(await fp(elsewhere, "fp2"));
    // The probe fields are the record's.
    expect(commits[0]!.ops[0]).toMatchObject({ kind: "media", duration: "10", audio: { sampleRate: 48000, channels: 2 } });
    expect(assets.a3!.location.root.kind).toBe("legacy");
    expect(assets.a4!.location.root.kind).toBe("legacy");
    // Converted ones are left alone after.
    await relink.atOpen("p");
    expect(commits).toHaveLength(2);
  });

  test("a read-only project (OLD_LAYOUT) is never converted", async () => {
    const { relink, commits, assets } = await setup(true);
    await relink.atOpen("p");
    expect(commits).toHaveLength(0);
    expect(assets.a1!.location.root.kind).toBe("legacy");
    await expect(Effect.runPromise(Effect.flip(relink.relink("p", "main", "a1")))).resolves.toMatchObject({ code: "PROJECT_READ_ONLY" });
  });

  test("a branch whose lease is held elsewhere is never converted (its own readOnly)", async () => {
    const { relink, commits, assets, state } = await setup();
    // `status.readOnly` is the project's alone; `main`'s lease reason is `branches[].readOnly` (U2 stage 3 Task 12).
    state.mainReadOnly = "LEASE_HELD";
    await relink.atOpen("p");
    expect(commits).toHaveLength(0);
    expect(assets.a1!.location.root.kind).toBe("legacy");
    await expect(Effect.runPromise(Effect.flip(relink.relink("p", "main", "a1")))).resolves.toMatchObject({ code: "PROJECT_READ_ONLY", details: { reason: "LEASE_HELD", branch: "main", projectId: "p" }, fix: "fix of LEASE_HELD" });
    state.mainReadOnly = undefined;
    await relink.atOpen("p");
    expect(commits.map((c) => c.ops[0]!.id)).toEqual(["a1", "a2"]);
  });

  test("a branch catching up is skipped at open and converted when it runs again after the swap (#762)", async () => {
    const { relink, commits, assets, state } = await setup();
    state.catchingUp = ["main"];
    await relink.atOpen("p");
    expect(commits).toHaveLength(0);
    expect(assets.a1!.location.root.kind).toBe("legacy");
    // The swap (the store's `rebuilt` event runs the open's conversion again, media/wiring.ts).
    state.catchingUp = undefined;
    await relink.atOpen("p");
    expect(commits.map((c) => c.ops[0]!.id)).toEqual(["a1", "a2"]);
  });

  test("a merged or archived branch is never converted at open (#639): its conversion would make it active again", async () => {
    for (const mainState of ["merged", "archived"]) {
      const { relink, commits, assets, state } = await setup();
      state.mainState = mainState;
      await relink.atOpen("p");
      expect(commits).toHaveLength(0);
      expect(assets.a1!.location.root.kind).toBe("legacy");
      state.mainState = "active";
      await relink.atOpen("p");
      expect(commits.map((c) => c.ops[0]!.id)).toEqual(["a1", "a2"]);
    }
  });

  test("a merge landing after the branch list was read: the store refuses the open's conversion, not an explicit relink (#639)", async () => {
    const { relink, commits, assets, state } = await setup();
    state.mergedInStore = true;
    await relink.atOpen("p");
    expect(commits).toHaveLength(0);
    expect(assets.a1!.location.root.kind).toBe("legacy");
    const r = await Effect.runPromise(relink.relink("p", "main", "a1"));
    expect(r).toMatchObject({ asset: "a1", relinked: true });
  });

  test("asset.relink converts one asset and says why it cannot", async () => {
    const { relink, commits } = await setup();
    const r = await Effect.runPromise(relink.relink("p", "main", "a2"));
    expect(r).toMatchObject({ asset: "a2", relinked: true, location: { root: { kind: "folder", id: FOLDER }, path: "b.wav" }, rev: 5 });
    expect(commits).toHaveLength(1);
    expect(await Effect.runPromise(relink.relink("p", "main", "a2"))).toEqual({ asset: "a2", unchanged: true });
    const flip = (asset: string) => Effect.runPromise(Effect.flip(relink.relink("p", "main", asset)));
    await expect(flip("a3")).resolves.toMatchObject({ code: "ORIGINALS_MISSING", details: { asset: "a3" } });
    await expect(flip("a4")).resolves.toMatchObject({ code: "ASSET_CHANGED", details: { asset: "a4" } });
    await expect(flip("a9")).resolves.toMatchObject({ code: "ASSET_NOT_FOUND" });
    expect(commits).toHaveLength(1);
  });

  test("asset.relink hashes a file whole only up to RELINK_HASH_MAX; a larger one's hash is the hash fill's (#218: within fin's call)", async () => {
    const { relink, assets, dir } = await setup();
    const big = join(dir, "footage", "big.wav");
    writeFileSync(big, Buffer.alloc(RELINK_HASH_MAX + 1, 9));
    assets.a5 = { kind: "media", location: { root: { kind: "legacy" }, path: relative(dir, big) }, fingerprint: await fp(big, "fp1"), duration: "10", audio: { sampleRate: 48000, channels: 2 } };
    expect(await Effect.runPromise(relink.relink("p", "main", "a5"))).toMatchObject({ asset: "a5", relinked: true });
    expect(assets.a5.fingerprint).toBe(await fp(big, "fp2"));
    expect(assets.a5.contentHash).toBeUndefined();
  });

  test("a user's edit landing while an asset is converted is kept (review B4)", async () => {
    const { relink, assets, commits, hooks, apply } = await setup();
    // The open's conversion read a2's file; before it commits, a person renames the asset.
    let edited = false;
    const first = { done: false };
    hooks.beforeSnapshot = () => {
      // The first snapshot is the loop's: the edit lands after it, before a2's commit.
      first.done = true;
      hooks.beforeSnapshot = () => {
        apply([{ op: "asset.update", id: "a2", name: "Interview" }]);
        edited = true;
      };
    };
    await relink.atOpen("p");
    expect(first.done && edited).toBe(true);
    // a1 converted; a2 skipped (tried again at the next open), its edit intact.
    expect(commits.map((c) => c.ops[0]!.id)).toEqual(["a1"]);
    expect(assets.a2).toMatchObject({ name: "Interview", location: { root: { kind: "legacy" } } });
    await relink.atOpen("p");
    expect(commits.map((c) => c.ops[0]!.id)).toEqual(["a1", "a2"]);
    expect(assets.a2).toMatchObject({ name: "Interview", location: { root: { kind: "folder", id: FOLDER }, path: "b.wav" } });
  });

  test("an edit landing between the head read and the commit is kept too (review B4)", async () => {
    const { relink, assets, commits, hooks, apply } = await setup();
    hooks.beforeCommit = () => apply([{ op: "asset.update", id: "a2", name: "Interview" }]);
    // The commit is on the head it read (`expectRev`): refused, read again, edited: not converted.
    await expect(Effect.runPromise(Effect.flip(relink.relink("p", "main", "a2")))).resolves.toMatchObject({ code: "CONFLICT", details: { asset: "a2", reason: "assetEdited" } });
    expect(commits).toHaveLength(0);
    expect(assets.a2).toMatchObject({ name: "Interview", location: { root: { kind: "legacy" } } });
  });

  test("a concurrent relink of the same asset answers unchanged (review B4)", async () => {
    const { relink, commits, hooks, apply, elsewhere } = await setup();
    // Another relink converts a2 after this one's snapshot, before its commit.
    const other = { location: { root: { kind: "folder", id: FOLDER }, path: "b.wav" }, fingerprint: await fp(elsewhere, "fp2") };
    hooks.beforeSnapshot = () => {
      hooks.beforeSnapshot = () => apply([{ op: "asset.update", id: "a2", ...other }]);
    };
    expect(await Effect.runPromise(relink.relink("p", "main", "a2"))).toEqual({ asset: "a2", unchanged: true });
    expect(commits).toHaveLength(0);
  });
});
