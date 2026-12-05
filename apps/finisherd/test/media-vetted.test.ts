// The server's record of vetted originals (6E Task 25, OD2): a row only for an asset whose file
// this server probed for that project and saw committed by the same principal with the probe's
// location and fingerprint (arch D40, plan arch-schema9 Task 9.3), keeping the file's canonical
// path; kept in `control.db`, never in the project. Over a real project engine and fin-node's
// real probe; the agent runtime's unconfined stamp over the fake provider.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import type { FinError, Principal, Probe } from "@finisher/contracts";
import { type AssetLocation, type CommittedTx, SCHEMA_VERSION } from "@finisher/core-types";
import { blake3Hex, Engine, probe } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { FakeAdapter, type FakeScript } from "../src/agent/fake.ts";
import type { SessionSandbox } from "../src/agent/sandbox-input.ts";
import { AgentStore } from "../src/agent/store.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, controlDbPath, openControlStore } from "../src/control/db.ts";
import { assetProbe } from "../src/handlers-asset.ts";
import { folderKeyOf, LinkedFolders } from "../src/media/linked-folders.ts";
import { mediaWiring } from "../src/media/wiring.ts";
import { lastUnconfinedSessionAt, PROBE_LEDGER_TTL_MS, UnconfinedSessions, VettedOriginals } from "../src/media/vetted.ts";
import { addLogRootSource, scrubLogText } from "../src/plugins/host/log.ts";
import { rootsSignal, serverRootDirs } from "../src/plugins/host/roots.ts";
import { CONSOLE, LOCAL } from "../src/principal.ts";
import { makeRuntime, META, PEOPLE } from "./support/runtime-doubles.ts";
import { ORIGINAL_FS } from "../src/media/original-fs.ts";

/** A 1×1 PNG. */
const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");

let work: string;
let control: ControlStore;
let engine: Engine;
let dir: string;
let now: number;
let vetted: VettedOriginals;
let folders: LinkedFolders;

beforeEach(async () => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-vetted-")));
  for (const d of ["sd", "sd2"]) mkdirSync(join(work, d));
  control = openControlStore(join(work, "sd"), { serverId: "sid", checkpoint: false });
  dir = join(work, "projects", "film");
  engine = await Engine.create(join(work, "engine-sd"), dir, "P", "25");
  now = 1_000_000;
  folders = new LinkedFolders(control.db, () => now);
  vetted = new VettedOriginals(control.db, { clock: () => now, folders, roots: () => ({ project: dir, libraries: [] }) });
});

afterEach(async () => {
  await engine.close();
  await control.close();
  rmSync(work, { recursive: true, force: true });
});

const agent = (projectId: string): Principal => ({ kind: "agent", id: "01agent000000000000000000a", scopes: ["project.write"], projects: [projectId], branches: "*", human: false });
const png = (path: string): string => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, PNG);
  return path;
};
const projects = (): ChainProjects => ({ isOpen: () => true, dirOf: () => dir, resolveBranch: (_p, b) => Effect.succeed(b), branches: () => Effect.succeed([]) });

type Answer = Probe & { readonly path?: string; readonly location?: AssetLocation };
/** `asset.probe` for `principal`, as the handler runs it after the chain (fin-node's real probe). */
const probeAs = (principal: Principal, path: string, projectId = engine.projectId): Promise<Answer> =>
  Effect.runPromise(assetProbe({ registry: { ensure: () => Effect.void, snapshot: () => Effect.die("unused") }, projects: projects(), vetted }, principal, projectId, path) as Effect.Effect<Answer, FinError>);

let txs = 0;
/** Commits `ops` on `main` and runs the handler's step after `tx.commit` for `principal`. */
async function commit(principal: Principal, ops: unknown[]): Promise<CommittedTx> {
  const baseRev = JSON.parse(await engine.snapshot("main")).rev as number;
  const c = JSON.parse(await engine.commit(JSON.stringify({ txId: `t${++txs}`, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops }))) as CommittedTx;
  await Effect.runPromise(vetted.committed(engine.projectId, principal, c));
  vetted.recorded(engine.projectId, c);
  return c;
}
/** `commit` after the server's commit gate claims the linked folders its ops name (review of batch 2, B2). */
async function gatedCommit(principal: Principal, ops: unknown[]): Promise<CommittedTx> {
  await Effect.runPromise(vetted.claimFolders({ ops }, principal));
  return commit(principal, ops);
}
/** The gate's refusal of `ops`; nothing is committed. */
const refused = (principal: Principal, ops: unknown[]): Promise<FinError> => Effect.runPromise(Effect.flip(vetted.claimFolders({ ops }, principal)));
/** The `asset.add` of probe `p` at `location` (the answer's own by default). */
const add = (p: Answer, id = "$a", location: AssetLocation | undefined = p.location) => ({ op: "asset.add", id, kind: "image", location, fingerprint: p.fingerprint, image: p.image });
const FOLDER_ELSEWHERE = "01jf00000000000000000000ee";
const FP_OTHER = "fp2:" + "0".repeat(64);

describe("the pending linked folder (arch-schema9 Task 7.2)", () => {
  test("the_commit_that_consumes_the_probe_writes_the_folder", async () => {
    const take = png(join(work, "home", "shoot", "take.png"));
    const p = await probeAs(CONSOLE, take);
    expect(folders.list()).toEqual([]);
    // A second probe below the same folder, before any commit, shares its pending id.
    const sibling = png(join(work, "home", "shoot", "sub", "b.png"));
    const chosen = await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, sibling, p.fingerprint));
    const first = vetted.ledger.pending();
    expect(first).toEqual([{ id: first[0]!.id, root: join(work, "home", "shoot") }]);
    expect(chosen).toEqual({ path: sibling, root: { kind: "folder", id: first[0]!.id, path: "sub/b.png", pending: first[0] } });
    // The answer names the location a record holds, and the canonical path for display.
    expect(p).toMatchObject({ path: take, location: { root: { kind: "folder", id: first[0]!.id }, path: "take.png" } });
    // A commit by another principal registers the folder a live entry holds (a folder grants
    // nothing: review of batch 2, B2), and vets nothing; the prober's commit then consumes its probe.
    const other = await gatedCommit(LOCAL, [add(p)]);
    const row = { id: first[0]!.id, root: join(work, "home", "shoot"), rootKey: folderKeyOf(join(work, "home", "shoot")), createdAt: now };
    expect(folders.list()).toEqual([{ ...row, createdBy: "local:local" }]);
    expect(vetted.get(engine.projectId, other.bindings.$a!)).toBeUndefined();
    const mine = await gatedCommit(CONSOLE, [add(p, "$b")]);
    expect(folders.list()).toEqual([{ ...row, createdBy: "local:local" }]);
    expect(vetted.get(engine.projectId, mine.bindings.$b!)).toMatchObject({ path: take, by: "person" });
    // By fingerprint over the project's rows (8C Task 16 re-review): this project's, no other's.
    expect(vetted.holds(engine.projectId, p.fingerprint)).toBe(true);
    expect(vetted.holds("01otherproject000000000000", p.fingerprint)).toBe(false);
    expect(vetted.holds(engine.projectId, `fp2:${"9".repeat(64)}`)).toBe(false);
    // Registered: a later probe below it names it without a pending folder.
    expect((await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, take, p.fingerprint)))?.root).toEqual({ kind: "folder", id: first[0]!.id, path: "take.png" });
    // Inside the project folder: no folder at all.
    const inside = png(join(dir, "media", "c.png"));
    expect((await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, inside, p.fingerprint)))?.root).toEqual({ kind: "project", path: "media/c.png" });
  });

  test("an_expired_pending_folder_is_refused_before_commit", async () => {
    // Review of batch 2, B2: an id no live entry holds and no row maps would be offline here
    // for good; the commit is refused and nothing is written.
    const take = png(join(work, "away", "take.png"));
    const p = await probeAs(CONSOLE, take);
    expect(vetted.ledger.pending()).toHaveLength(1);
    now += PROBE_LEDGER_TTL_MS + 1;
    expect(vetted.ledger.pending()).toEqual([]);
    const e = await refused(CONSOLE, [add(p)]);
    expect(e).toMatchObject({ code: "ASSET_ROOT_UNMAPPED", details: { asset: "$a", root: p.location!.root }, fix: "probe the file again" });
    expect(folders.list()).toEqual([]);
    expect(JSON.parse(await engine.snapshot("main")).rev).toBe(0);
    // Without the server's roots (`roots` unset) a probe chooses nothing.
    const plain = new VettedOriginals(control.db, { clock: () => now, folders });
    expect(await Effect.runPromise(plain.noteProbe(CONSOLE, engine.projectId, take, p.fingerprint))).toBeUndefined();
  });

  test("a_pending_folder_from_before_a_restart_is_refused", async () => {
    const p = await probeAs(CONSOLE, png(join(work, "away", "take.png")));
    // The ledger is in memory: a new server holds no entry for it.
    vetted = new VettedOriginals(control.db, { clock: () => now, folders, roots: () => ({ project: dir, libraries: [] }) });
    expect((await refused(CONSOLE, [add(p)])).code).toBe("ASSET_ROOT_UNMAPPED");
    expect(folders.list()).toEqual([]);
  });

  test("a_folder_neither_registered_nor_pending_is_refused_and_a_known_one_passes", async () => {
    const file = png(join(work, "home", "take.png"));
    const p = JSON.parse(await probe(file)) as Probe;
    const unknown = { root: { kind: "folder" as const, id: FOLDER_ELSEWHERE }, path: "take.png" };
    expect((await refused(CONSOLE, [add(p, "$a", unknown)])).details).toEqual({ asset: "$a", root: unknown.root });
    // The server's own commit gate refuses it too (a plugin command's commit passes through it).
    const media = mediaWiring({} as never, { onDrop: () => undefined }, () => undefined, undefined, control.db);
    const tx = { ops: [add(p, "$a", unknown)] };
    const e = await Effect.runPromise(Effect.flip(media.commitGate(engine.projectId, { project: dir, libraries: {}, folders: {} }, tx, undefined)));
    expect(e.code).toBe("ASSET_ROOT_UNMAPPED");
    // Registered, or below the project: nothing to claim.
    folders.register({ id: FOLDER_ELSEWHERE, root: join(work, "home") }, CONSOLE);
    await gatedCommit(CONSOLE, [add(p, "$a", unknown), add(p, "$b", { root: { kind: "project" }, path: "x.png" })]);
    expect(folders.list()).toHaveLength(1);
  });

  test("concurrent_probes_in_one_new_folder_share_one_id", async () => {
    // Review of batch 2, B1: both probes read the ledger before either noted its probe.
    const a = png(join(work, "x", "a.png"));
    const b = png(join(work, "x", "b.png"));
    const [pa, pb] = await Promise.all([probeAs(CONSOLE, a), probeAs(CONSOLE, b)]);
    expect(pa.location!.root).toEqual(pb.location!.root);
    expect(vetted.ledger.pending()).toHaveLength(1);
    await gatedCommit(CONSOLE, [add(pa)]);
    await gatedCommit(CONSOLE, [add(pb)]);
    expect(folders.list().map((f) => f.root)).toEqual([join(work, "x")]);
    // Direct notes too, many at once.
    const many = await Promise.all(["c", "d", "e"].map((n) => Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, png(join(work, "y", `${n}.png`)), pa.fingerprint))));
    expect(new Set(many.map((f) => (f?.root as { id?: string } | undefined)?.id)).size).toBe(1);
  });

  test("a_pending_folder_is_a_plugin_redaction_root_right_after_it_becomes_pending (#761)", async () => {
    // As `server.ts` wires it: the plugin roots' source reads the linked folders, pending ones too
    // (`media.rootDirs`), again only after the signal, which the ledger fires itself
    // (`media.onPendingFolders`). A root with a space: the shape scan alone keeps its tail.
    const shoot = join(work, "home", "My Shoot");
    const take = png(join(shoot, "take.png"));
    const changed = rootsSignal();
    let bumps = 0;
    const off = vetted.ledger.onPendingChange(() => (bumps++, changed.bump()));
    const folderDirs = () => Object.fromEntries([...vetted.ledger.pending(), ...folders.list()].map((f) => [f.id, f.root]));
    const remove = addLogRootSource(serverRootDirs(() => [], () => ({ libraries: {}, folders: folderDirs() })), changed.subscribe);
    try {
      expect(scrubLogText(`open ${take}`)).toBe(`open <path> ${join("Shoot", "take.png")}`);
      const p = await probeAs(CONSOLE, take);
      expect(vetted.ledger.pending().map((f) => f.root)).toEqual([shoot]);
      // No other change: the next line loses the pending folder whole.
      expect(scrubLogText(`open ${take}`)).toBe("open <path>");
      // A second probe below it changes no pending folder: no signal.
      const before = bumps;
      await probeAs(CONSOLE, png(join(shoot, "b.png")));
      expect(bumps).toBe(before);
      // Expired: gone from the ledger's next use on.
      now += PROBE_LEDGER_TTL_MS + 1;
      expect(vetted.ledger.size).toBe(0);
      expect(bumps).toBe(before + 1);
      expect(scrubLogText(`open ${take}`)).toBe(`open <path> ${join("Shoot", "take.png")}`);
      // Probed again and committed: registered, so still a root after its entry is taken.
      const again = await probeAs(CONSOLE, take);
      expect(scrubLogText(`open ${take}`)).toBe("open <path>");
      await gatedCommit(CONSOLE, [add(again)]);
      expect(vetted.ledger.pending()).toEqual([]);
      expect(scrubLogText(`open ${take}`)).toBe("open <path>");
      expect(p.location?.root).toMatchObject({ kind: "folder" });
    } finally {
      remove();
      off();
    }
  });

  test("a_throwing_pending_listener_fails_no_ledger_change_and_the_others_still_hear (#761 review)", () => {
    const f = { id: "01jf00000000000000000000fe", root: join(work, "thrown") };
    let heard = 0;
    const offs = [vetted.ledger.onPendingChange(() => { throw new Error("listener"); }), vetted.ledger.onPendingChange(() => void heard++)];
    try {
      expect(() => vetted.ledger.reserve(f)).not.toThrow();
      expect(vetted.ledger.pending()).toEqual([f]);
      expect(() => vetted.ledger.release(f.id)).not.toThrow();
      // Released whole: no reservation leaks.
      expect(vetted.ledger.pending()).toEqual([]);
      expect(heard).toBe(2);
    } finally {
      offs.forEach((off) => off());
    }
  });

  test("a_probe_that_reused_a_folder_and_noted_nothing_keeps_the_minters_reservation", async () => {
    // Re-review of batch 2, fix 2: A minted F and holds it, not noted yet (its reservation, as
    // `noteProbe` makes it); B reuses F, notes nothing (a folder, not a file) and must not drop
    // A's reservation; C in the same directory then reuses F instead of minting another.
    const shoot = join(work, "shoot");
    mkdirSync(join(shoot, "sub"), { recursive: true });
    const f = { id: "01jf00000000000000000000ff", root: shoot };
    vetted.ledger.reserve(f);
    expect(await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, join(shoot, "sub"), FP_OTHER))).toBeUndefined();
    expect(vetted.ledger.pending()).toEqual([f]);
    const c = await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, png(join(shoot, "c.png")), FP_OTHER));
    expect(c?.root).toEqual({ kind: "folder", id: f.id, path: "c.png", pending: f });
    expect(vetted.ledger.pending()).toEqual([f]);
  });

  test("a_reservation_outlives_its_minter_while_a_probe_that_reused_it_is_in_flight", async () => {
    // Review of batch 2, polish b: holds are counted. A minted F (one hold); B reused it (a
    // second); A noted nothing and released: B still holds F, so C reuses it, not a new id.
    const shoot = join(work, "shoot2");
    mkdirSync(shoot, { recursive: true });
    const f = { id: "01jf00000000000000000000fa", root: shoot };
    vetted.ledger.reserve(f);
    vetted.ledger.reserve(f);
    vetted.ledger.release(f.id);
    expect(vetted.ledger.pending()).toEqual([f]);
    const c = await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, png(join(shoot, "c.png")), FP_OTHER));
    expect(c?.root).toEqual({ kind: "folder", id: f.id, path: "c.png", pending: f });
    // B done: C's entry holds F now.
    vetted.ledger.release(f.id);
    expect(vetted.ledger.pending()).toEqual([f]);
    // Through `noteProbe`: probes at once below a new folder, one noting nothing, share one id.
    const fresh = join(work, "shoot3");
    mkdirSync(join(fresh, "sub"), { recursive: true });
    const [none, d] = await Promise.all([
      Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, join(fresh, "sub"), FP_OTHER)),
      Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, png(join(fresh, "d.png")), FP_OTHER)),
    ]);
    expect(none).toBeUndefined();
    const e = await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, png(join(fresh, "e.png")), FP_OTHER));
    expect((e?.root as { id?: string }).id).toBe((d?.root as { id?: string }).id);
  });

  test("a_dry_run_refuses_a_pending_folder_whose_root_another_id_holds", async () => {
    // Review of batch 2, polish a: the commit's `register` answers `{taken}` for it, so the dry
    // run refuses it too, and registers nothing.
    const shoot = join(work, "held");
    mkdirSync(shoot, { recursive: true });
    folders.register({ id: FOLDER_ELSEWHERE, root: shoot }, CONSOLE);
    const pending = { id: "01jf00000000000000000000fb", root: shoot };
    vetted.ledger.reserve(pending);
    const p = JSON.parse(await probe(png(join(shoot, "x.png")))) as Probe;
    const location = { root: { kind: "folder" as const, id: pending.id }, path: "x.png" };
    const dry = await Effect.runPromise(Effect.flip(vetted.checkFolders({ ops: [add(p, "$a", location)] })));
    expect(dry).toMatchObject({ code: "ASSET_ROOT_UNMAPPED", details: { asset: "$a", root: location.root } });
    expect((await refused(CONSOLE, [add(p, "$a", location)])).code).toBe("ASSET_ROOT_UNMAPPED");
    expect(folders.list().map((f) => f.id)).toEqual([FOLDER_ELSEWHERE]);
    // A pending folder at a free root passes the dry run, and stays unregistered.
    const free = { id: "01jf00000000000000000000fc", root: join(work, "free") };
    vetted.ledger.reserve(free);
    await Effect.runPromise(vetted.checkFolders({ ops: [add(p, "$a", { root: { kind: "folder", id: free.id }, path: "x.png" })] }));
    expect(folders.list().map((f) => f.id)).toEqual([FOLDER_ELSEWHERE]);
  });

  test("a_probe_that_notes_nothing_answers_no_location", async () => {
    // Review of batch 2, B2 (c): not a regular file, so no entry: no pending id is handed out.
    const folder = join(work, "desk", "sub");
    mkdirSync(folder, { recursive: true });
    expect(await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, folder, FP_OTHER))).toBeUndefined();
    expect(vetted.ledger.pending()).toEqual([]);
  });

  test.skipIf(process.platform === "win32")("a_file_name_no_location_can_hold_fails_the_probe", async () => {
    // Review of batch 2, item 4: the probe says why, so `fin` shows "rename the file".
    const bad = png(join(work, "desk", "CON.png"));
    const e = await Effect.runPromise(Effect.flip(assetProbe({ registry: { ensure: () => Effect.void, snapshot: () => Effect.die("unused") }, projects: projects(), vetted }, CONSOLE, engine.projectId, bad)));
    expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field: "path", reason: "reservedName" } });
    expect(e.fix).toMatch(/^Rename the file/);
    expect(vetted.ledger.pending()).toEqual([]);
  });
});

// Second review of batch 2, blocker 2: the probed file's real path is read at probe time, and so
// is each root's (a registry keeps the spelling a root had when it was added). A rename the
// volume sees as the same folder (case on a case-insensitive volume: here a rename and a link
// at the old spelling, which realpath answers alike) keeps the root's files under its id.
describe("roots read as they are spelled now", () => {
  const FOLDER = "01jf0000000000000000000009";
  const LIB = "01jd0000000000000000000009";
  const FP = "fp2:" + "0".repeat(64);
  /** Renames `from` to `to`, a change of case; answers whether the volume ignores case. */
  const recase = (from: string, to: string): boolean => {
    renameSync(from, to);
    // A volume that ignores case (APFS and NTFS by default) still finds the folder at its old
    // spelling, and realpath answers the new one; elsewhere a link there stands in for that.
    if (existsSync(from)) return true;
    symlinkSync(to, from);
    return false;
  };

  test.skipIf(process.platform === "win32")("a_root_whose_spelling_went_stale_still_holds_its_files", async () => {
    const shoot = join(work, "media", "Shoot");
    const lib = join(work, "media", "Lib");
    const other = join(work, "media", "Other");
    for (const d of [shoot, lib, join(work, "elsewhere")]) mkdirSync(d, { recursive: true });
    symlinkSync(join(work, "elsewhere"), other);
    folders.register({ id: FOLDER, root: shoot }, CONSOLE);
    // A folder at a spelling that now resolves elsewhere, and one that is gone.
    folders.register({ id: "01jf000000000000000000000a", root: other }, CONSOLE);
    folders.register({ id: "01jf000000000000000000000b", root: join(work, "media", "Gone") }, CONSOLE);
    vetted = new VettedOriginals(control.db, { clock: () => now, folders, roots: () => ({ project: dir, libraries: [{ id: LIB, root: lib }] }) });
    const ignoresCase = recase(shoot, join(work, "media", "shoot"));
    recase(lib, join(work, "media", "lib"));
    const take = png(join(work, "media", "shoot", "day1", "take.png"));
    const rootOf = async (f: string) => (await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, f, FP)))?.root;
    expect(await rootOf(take)).toEqual({ kind: "folder", id: FOLDER, path: "day1/take.png" });
    const clip = png(join(work, "media", "lib", "clip.png"));
    expect(await rootOf(clip)).toEqual({ kind: "library", id: LIB, path: "clip.png" });
    // `other` is a folder of its own only where the volume tells it from `Other`.
    if (ignoresCase) return;
    const away = png(join(work, "media", "other", "x.png"));
    expect(await rootOf(away)).toMatchObject({ kind: "folder", path: "x.png", pending: { root: join(work, "media", "other") } });
  });

  // Blocker 1's rule where the choice's inputs are read: a file whose real path has no UTF-8
  // spelling chooses no root (its string names a sibling).
  test.skipIf(process.platform !== "linux")("a_file_whose_real_path_has_no_utf8_spelling_chooses_no_root", async () => {
    const logged: string[] = [];
    vetted = new VettedOriginals(control.db, { clock: () => now, folders, log: (m) => logged.push(m), roots: () => ({ project: dir, libraries: [] }) });
    const raw = Buffer.concat([Buffer.from(join(work, "a")), Buffer.from([0xff])]);
    mkdirSync(raw);
    writeFileSync(Buffer.concat([raw, Buffer.from("/take.png")]), PNG);
    png(join(work, "a\uFFFD", "take.png"));
    symlinkSync(raw, join(work, "link"));
    expect(await Effect.runPromise(vetted.noteProbe(CONSOLE, engine.projectId, join(work, "link", "take.png"), FP))).toBeUndefined();
    expect(vetted.ledger.pending()).toEqual([]);
    expect(logged.join("\n")).toMatch(/no UTF-8 spelling/);
  });
});

describe("asset.probe answers the location (arch-schema9 Task 9.3)", () => {
  const LIB = "01jd00000000000000000000aa";

  test("probe_answers_per_root", async () => {
    const lib = join(work, "nas", "lib");
    mkdirSync(lib, { recursive: true });
    vetted = new VettedOriginals(control.db, { clock: () => now, folders, roots: () => ({ project: dir, libraries: [{ id: LIB, root: lib }] }) });
    const inProject = await probeAs(CONSOLE, png(join(dir, "media", "a.png")));
    expect(inProject).toMatchObject({ kind: "image", path: join(dir, "media", "a.png"), location: { root: { kind: "project" }, path: "media/a.png" } });
    const inLibrary = await probeAs(CONSOLE, png(join(lib, "day 1", "b.png")));
    expect(inLibrary).toMatchObject({ path: join(lib, "day 1", "b.png"), location: { root: { kind: "library", id: LIB }, path: "day 1/b.png" } });
    const outside = await probeAs(CONSOLE, png(join(work, "desk", "c.png")));
    const [pending] = vetted.ledger.pending();
    expect(outside).toMatchObject({ path: join(work, "desk", "c.png"), location: { root: { kind: "folder", id: pending!.id }, path: "c.png" } });
    // Each commits as probed and is vetted by its location; the row keeps the canonical path.
    const c = await commit(CONSOLE, [add(inProject, "$p"), add(inLibrary, "$l"), add(outside, "$f")]);
    for (const [ref, file] of [["$p", inProject], ["$l", inLibrary], ["$f", outside]] as const) {
      expect(vetted.get(engine.projectId, c.bindings[ref]!)).toMatchObject({ path: file.path, fingerprint: file.fingerprint, by: "person" });
    }
    // The model holds the locations, never the absolute paths.
    const assets = (JSON.parse(await engine.snapshot("main")) as { project: { assets: Record<string, { location?: unknown; path?: unknown }> } }).project.assets;
    expect(assets[c.bindings.$l!]).toMatchObject({ location: inLibrary.location });
    expect(Object.values(assets).some((a) => a.path !== undefined)).toBe(false);
  });

  test("a_commit_of_another_location_than_probed_is_not_vetted", async () => {
    const file = png(join(dir, "x.png"));
    const p = await probeAs(CONSOLE, file);
    const c = await commit(CONSOLE, [add(p, "$a", { root: { kind: "project" }, path: "elsewhere/x.png" })]);
    expect(vetted.get(engine.projectId, c.bindings.$a!)).toBeUndefined();
    // The probe was not consumed by that commit: the right location still vets.
    const d = await commit(CONSOLE, [add(p, "$b")]);
    expect(vetted.get(engine.projectId, d.bindings.$b!)).toMatchObject({ path: file });
  });

  test("probe_answers_the_content_hash_and_the_asset_keeps_it", async () => {
    // Plan arch-schema9 Task 9 point 2: a file of at most 256 MiB is hashed at probe, whole.
    const p = await probeAs(CONSOLE, png(join(dir, "media", "h.png")));
    expect(p.contentHash).toBe(`blake3:${blake3Hex(PNG)}`);
    const c = await commit(CONSOLE, [{ ...add(p), contentHash: p.contentHash }]);
    const assets = (JSON.parse(await engine.snapshot("main")) as { project: { assets: Record<string, { contentHash?: string }> } }).project.assets;
    expect(assets[c.bindings.$a!]!.contentHash).toBe(p.contentHash);
  });
});

describe("the vetted-originals record (6E Task 25)", () => {
  test("vetted_after_probe_and_add", async () => {
    // A person's file anywhere, by its absolute path.
    const outside = png(join(work, "home", "footage", "take.png"));
    const p = await probeAs(CONSOLE, outside);
    const c = await commit(CONSOLE, [add(p)]);
    const id = c.bindings.$a!;
    const st = statSync(outside, { bigint: true });
    expect(vetted.get(engine.projectId, id)).toEqual({
      projectId: engine.projectId,
      asset: id,
      path: outside,
      fileId: { dev: String(st.dev), ino: String(st.ino) },
      fingerprint: p.fingerprint,
      vettedAt: now,
      by: "person",
      how: "probe",
      declined: [],
    });
    // An agent's file inside its project, named below the project folder.
    const inside = png(join(dir, "clip.png"));
    const q = await probeAs(agent(engine.projectId), inside);
    expect(q.location).toEqual({ root: { kind: "project" }, path: "clip.png" });
    const d = await commit(agent(engine.projectId), [add(q, "$b")]);
    expect(vetted.get(engine.projectId, d.bindings.$b!)).toMatchObject({ path: inside, by: "agent", how: "probe" });
    // A principal no record trusts (a plugin) vets nothing, though its probe answers a location.
    const plugin: Principal = { kind: "plugin", id: "p1", scopes: ["project.write"], projects: "*", branches: "*", human: false };
    const r = await probeAs(plugin, png(join(dir, "plug.png")));
    expect(r.location).toEqual({ root: { kind: "project" }, path: "plug.png" });
    expect(vetted.get(engine.projectId, (await commit(plugin, [add(r, "$c")])).bindings.$c!)).toBeUndefined();
  });

  test("replayed_commit_keeps_the_row", async () => {
    // A retried `txId` returns the same committed tx after its probe was used: the row stays.
    const file = png(join(work, "home", "again.png"));
    const p = await probeAs(CONSOLE, file);
    const c = await commit(CONSOLE, [add(p)]);
    await Effect.runPromise(vetted.committed(engine.projectId, CONSOLE, c));
    expect(vetted.get(engine.projectId, c.bindings.$a!)).toMatchObject({ path: file, fingerprint: p.fingerprint });
  });

  // Windows reads no mount table: a volume of its own there is a share or another drive, which a
  // test cannot make, and a folder of the system drive shares the local file's lane (#861).
  test.skipIf(process.platform === "win32")("replayed_commit_on_a_stalled_volume_drops_the_row_and_vets_the_rest (#218, fail closed)", async () => {
    const onNas = png(join(work, "nas", "a.png"));
    const local = png(join(work, "home", "b.png"));
    const pa = await probeAs(CONSOLE, onNas);
    const pb = await probeAs(CONSOLE, local);
    const c = await commit(CONSOLE, [add(pa, "$a"), add(pb, "$b")]);
    expect(vetted.get(engine.projectId, c.bindings.$a!)).toBeDefined();
    // The share holding the first file stops answering: its mount is stuck.
    ORIGINAL_FS.setMounts(() => ["/", join(work, "nas")]);
    let answer!: () => void;
    // A call on the share's mount point marks the share.
    void ORIGINAL_FS.call(join(work, "nas"), () => new Promise<void>((r) => (answer = r)), { deadlineMs: 50 }).catch(() => undefined);
    try {
      // Bounded: a wait that never ends would leave the place stuck for every later test.
      for (const end = Date.now() + 5_000; !ORIGINAL_FS.stuck().some((x) => x.mount === join(work, "nas")); await new Promise((r) => setTimeout(r, 10))) {
        if (Date.now() > end) throw new Error(`the share was not marked: ${JSON.stringify(ORIGINAL_FS.stuck())}`);
      }
      // Replayed: the first row cannot be checked against its file now, so it is dropped; the second still is.
      await Effect.runPromise(vetted.committed(engine.projectId, CONSOLE, c));
      expect(vetted.get(engine.projectId, c.bindings.$a!)).toBeUndefined();
      expect(vetted.get(engine.projectId, c.bindings.$b!)).toMatchObject({ path: local, fingerprint: pb.fingerprint });
    } finally {
      answer();
      ORIGINAL_FS.setMounts(undefined);
    }
  });

  test("not_vetted_without_probe", async () => {
    const file = png(join(work, "home", "take.png"));
    // The right fingerprint, read here, not by a probe the server made: a raw commit.
    const p = JSON.parse(await probe(file)) as Probe;
    const raw = await commit(CONSOLE, [add(p, "$a", { root: { kind: "folder", id: FOLDER_ELSEWHERE }, path: "take.png" })]);
    expect(vetted.get(engine.projectId, raw.bindings.$a!)).toBeUndefined();
    // Probed by one principal, committed by another; probed, then committed with another fingerprint.
    const probed = await probeAs(CONSOLE, file);
    const other = await commit(LOCAL, [add(probed)]);
    expect(vetted.get(engine.projectId, other.bindings.$a!)).toBeUndefined();
    const wrong = await commit(CONSOLE, [add({ ...probed, fingerprint: FP_OTHER })]);
    expect(vetted.get(engine.projectId, wrong.bindings.$a!)).toBeUndefined();
    expect(vetted.list(engine.projectId)).toEqual([]);
  });

  test("not_vetted_from_an_opened_project", async () => {
    // A project folder opened with assets already in it (copied in, imported, merged or pulled):
    // its records arrive through the registry's hooks, never through a client's commit.
    const file = png(join(work, "home", "take.png"));
    const p = JSON.parse(await probe(file)) as Probe;
    const baseRev = JSON.parse(await engine.snapshot("main")).rev as number;
    const c = JSON.parse(await engine.commit(JSON.stringify({ txId: "copied", author: "elsewhere", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops: [add(p, "$a", { root: { kind: "folder", id: FOLDER_ELSEWHERE }, path: "take.png" })] }))) as CommittedTx;
    const media = mediaWiring({} as never, { onDrop: () => undefined }, () => undefined, undefined, control.db);
    await engine.close();
    engine = await Engine.open(join(work, "engine-sd"), dir);
    media.onOpened(engine.projectId);
    media.onCommitted(engine.projectId, c);
    expect(new VettedOriginals(control.db).list(engine.projectId)).toEqual([]);
  });

  test("probe_ledger_is_per_project_and_expires", async () => {
    // A probe for another project vets nothing here.
    const file = png(join(dir, "take.png"));
    const p = await probeAs(CONSOLE, file, "01otherproject000000000000");
    expect((await commit(CONSOLE, [add(p)])).bindings.$a).toSatisfy((id: string) => vetted.get(engine.projectId, id) === undefined);
    // Older than 10 minutes: nothing; within them: vetted, once (the commit consumes the probe).
    await probeAs(CONSOLE, file);
    now += PROBE_LEDGER_TTL_MS + 1;
    expect(vetted.get(engine.projectId, (await commit(CONSOLE, [add(p)])).bindings.$a!)).toBeUndefined();
    await probeAs(CONSOLE, file);
    now += PROBE_LEDGER_TTL_MS - 1;
    const first = await commit(CONSOLE, [add(p)]);
    expect(vetted.get(engine.projectId, first.bindings.$a!)).toMatchObject({ fingerprint: p.fingerprint });
    const again = await commit(CONSOLE, [add(p)]);
    expect(vetted.get(engine.projectId, again.bindings.$a!)).toBeUndefined();
    expect(vetted.ledger.size).toBe(0);
  });

  test("vetted_record_not_in_the_project", async () => {
    const file = png(join(work, "home", "take.png"));
    const p = await probeAs(CONSOLE, file);
    const c = await commit(CONSOLE, [add(p)]);
    const row = vetted.get(engine.projectId, c.bindings.$a!)!;
    expect(row).toBeDefined();
    await engine.close();
    // The model keeps the asset's own location and fingerprint (its `asset.add`); the record of
    // having vetted them is the server's: no file of the folder (`.finisher/` included) is a
    // control database or holds the record's file identity.
    const files = (d: string): string[] => readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(d, e.name)) : [join(d, e.name)]));
    expect(files(dir).filter((f) => /control\.db|vetted/.test(relative(dir, f)))).toEqual([]);
    expect(controlDbPath(join(work, "sd")).startsWith(dir)).toBe(false);
    for (const f of files(dir)) expect(readFileSync(f).includes(`"ino":"${row.fileId.ino}"`)).toBe(false);
    // The folder carried to another server (its own `control.db`) brings no row.
    engine = await Engine.open(join(work, "engine-sd"), dir);
    const elsewhere = openControlStore(join(work, "sd2"), { serverId: "sid2", checkpoint: false });
    expect(new VettedOriginals(elsewhere.db).list(engine.projectId)).toEqual([]);
    await elsewhere.close();
  });

  test("remove_and_undo_drop_the_row", async () => {
    const a = png(join(work, "home", "a.png"));
    const b = png(join(work, "home", "b.png"));
    const pa = await probeAs(CONSOLE, a);
    const pb = await probeAs(CONSOLE, b);
    const ca = await commit(CONSOLE, [add(pa)]);
    const cb = await commit(CONSOLE, [add(pb)]);
    const [ia, ib] = [ca.bindings.$a!, cb.bindings.$a!];
    expect(vetted.list(engine.projectId).map((r) => r.asset).sort()).toEqual([ia, ib].sort());
    await commit(CONSOLE, [{ op: "asset.remove", id: ia }]);
    expect(vetted.get(engine.projectId, ia)).toBeUndefined();
    // The undo of b's add: every record the history op wrote goes through `recorded`.
    const undone = JSON.parse(await engine.undo(JSON.stringify({ txId: "u1", author: "test", branch: "main" }))) as { committed: CommittedTx[] };
    for (const r of undone.committed) vetted.recorded(engine.projectId, r);
    // The last record was the remove of a: its undo re-adds a (no row), and b's row stays.
    expect(vetted.get(engine.projectId, ia)).toBeUndefined();
    expect(vetted.get(engine.projectId, ib)).toBeDefined();
    const again = JSON.parse(await engine.undo(JSON.stringify({ txId: "u2", author: "test", branch: "main" }))) as { committed: CommittedTx[] };
    for (const r of again.committed) vetted.recorded(engine.projectId, r);
    expect(vetted.get(engine.projectId, ib)).toBeUndefined();
  });
});

describe("lastUnconfinedSessionAt (6E Task 25)", () => {
  let agentDir: string;
  let agentControl: ControlStore;
  let store: AgentStore;
  const clock = manualClock(5_000_000);
  const closers: Array<() => Promise<void>> = [];

  beforeEach(() => {
    agentDir = mkdtempSync(join(tmpdir(), "fin-unconfined-"));
    agentControl = openControlStore(agentDir, { serverId: "sid", checkpoint: false });
    store = new AgentStore(agentControl, agentDir, clock, systemIds(clock));
  });
  afterEach(async () => {
    for (const c of closers.splice(0)) await c();
    await agentControl.close();
    rmSync(agentDir, { recursive: true, force: true });
  });

  const simple = (): FakeScript => JSON.parse(readFileSync(new URL("./fixtures/fake-scripts/simple.json", import.meta.url), "utf8")) as FakeScript;
  /** A fake session whose instance opens in a sandbox of `status`, prompted once; its runtime stays up until `close`. */
  async function promptIn(status: "enforced" | "disabled", unconfined: UnconfinedSessions): Promise<() => Promise<void>> {
    const box = { env: {}, status: { kind: status }, mode: "launcher", workspace: agentDir, spawn: () => Effect.die("unused") } as unknown as SessionSandbox;
    const h = makeRuntime({ store, control: agentControl }, FakeAdapter([simple()]), { clock, unconfined, sandboxes: { check: () => undefined, open: () => Effect.succeed(box) } });
    const close = () => h.runtime.close();
    closers.push(close);
    await h.runtime.boot();
    const { session } = await Effect.runPromise(h.runtime.start({ projectId: "P1" }, PEOPLE, META));
    await Effect.runPromise(h.runtime.prompt(session.id, "go", PEOPLE));
    for (const t0 = Date.now(); store.get(session.id)!.status !== "idle"; ) {
      if (Date.now() - t0 > 5000) throw new Error("timed out waiting for idle");
      await new Promise((r) => setTimeout(r, 5));
    }
    return close;
  }

  test("unconfined_session_stamped", async () => {
    const unconfined = new UnconfinedSessions(agentControl.db, () => clock.now());
    // Enforced: nothing stamped, and nothing live unconfined at the next start.
    await (await promptIn("enforced", unconfined))();
    unconfined.atStart();
    expect(lastUnconfinedSessionAt(agentControl.db)).toBeUndefined();
    // Disabled: stamped when its instance opened for the prompt.
    clock.advance(1_000);
    await promptIn("disabled", unconfined);
    const stamped = clock.now();
    expect(unconfined.lastAt()).toBe(stamped);
    // Still live when the server stopped: the next start stamps again, once.
    clock.advance(60_000);
    unconfined.atStart();
    expect(unconfined.lastAt()).toBe(stamped + 60_000);
    clock.advance(60_000);
    unconfined.atStart();
    expect(unconfined.lastAt()).toBe(stamped + 60_000);
  });

  test("unconfined_session_live_reads_as_now", () => {
    // Task 27 asks "no unconfined session since vetting": one still live counts as now.
    const unconfined = new UnconfinedSessions(agentControl.db, () => clock.now());
    unconfined.seen("s-live");
    const stamped = clock.now();
    clock.advance(5_000);
    expect(unconfined.lastAt()).toBe(stamped + 5_000);
    unconfined.ended("s-live");
    clock.advance(5_000);
    expect(unconfined.lastAt()).toBe(stamped);
  });
});
