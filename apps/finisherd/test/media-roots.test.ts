// The roots a record names (arch D40, plan arch-schema9 Task 7): which root an added file is
// under (the deepest of the project folder, a library and a linked folder, else a new linked
// folder at its parent directory), the `linked_folders` rows of `control.db` chain `media`, and
// the `Roots` JSON fin-node resolves a location with.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { auditDetailsValid, FinError } from "@finisher/contracts";
import type { AuditInput } from "../src/control/audit.ts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { CONTROL_CHAINS } from "../src/control/migrations.ts";
import { isUlid } from "../src/control/ulid.ts";
import { Registry } from "../src/library/registry.ts";
import { folderKeyOf, LinkedFolders, mediaFolderMap } from "../src/media/linked-folders.ts";
import { assetFile, assetPath, chooseRoot, liveSources, locationOf, locationPath, locationPathFix, locationPathProblem, projectRoots, type RootDirs, type Roots, type RootSources, rootsOf } from "../src/media/roots.ts";
import { holdLibraries, libraryIdsOf, type OpenProject, pushRoots, rootsFor } from "../src/open-project.ts";

const WIN = process.platform === "win32";
let base: string;
let store: ControlStore;
let folders: LinkedFolders;
let now = 1_000_000;
const by = { kind: "local", id: "console" };

beforeEach(() => {
  base = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-roots-")));
  mkdirSync(join(base, "data"));
  now = 1_000_000;
  store = openControlStore(join(base, "data"), { serverId: "sid", checkpoint: false });
  folders = new LinkedFolders(store.db, () => now);
});

afterEach(async () => {
  await store.close();
  rmSync(base, { recursive: true, force: true });
});

const file = (...parts: string[]): string => {
  const p = join(base, ...parts);
  mkdirSync(join(p, ".."), { recursive: true });
  writeFileSync(p, "x");
  return p;
};
const LIB = "01jd0000000000000000000001";
const sources = (over: Partial<RootSources> = {}): RootSources => ({
  project: join(base, "film"),
  libraries: [{ id: LIB, root: join(base, "lib") }],
  folders: folders.list(),
  ...over,
});
let minted = 0;
const mint = (): string => `01jf00000000000000000000${String(++minted).padStart(2, "0")}`;

describe("the root an added file is under (Task 7.1)", () => {
  test("media_chain_step_2_adds_linked_folders", () => {
    expect(CONTROL_CHAINS.get("media")).toMatchObject({ formatVersion: 3, minReaderVersion: 1 });
    const cols = (store.db.prepare("PRAGMA table_info(linked_folders)").all() as Array<{ name: string }>).map((c) => c.name);
    expect(cols).toEqual(["id", "root", "rootKey", "createdAt", "createdBy"]);
  });

  test("inside_the_project_or_a_library", () => {
    expect(chooseRoot(file("film", "media", "a.png"), sources(), mint)).toEqual({ kind: "project", path: "media/a.png" });
    expect(chooseRoot(file("lib", "day1", "a.mov"), sources(), mint)).toEqual({ kind: "library", id: LIB, path: "day1/a.mov" });
  });

  test("outside_both_a_new_folder_then_reused_for_a_sibling_and_a_subfolder", () => {
    const first = chooseRoot(file("home", "shoot", "take.mov"), sources(), mint);
    if (first.kind !== "folder" || first.pending === undefined) throw new Error("a new folder");
    expect(first).toEqual({ kind: "folder", id: first.pending.id, path: "take.mov", pending: { id: first.id, root: join(base, "home", "shoot") } });
    // Nothing is written by the choice: the row comes when a commit consumes the probe.
    expect(folders.list()).toEqual([]);
    // Before the commit, a second probe below the same folder reuses the pending id.
    expect(chooseRoot(file("home", "shoot", "b.mov"), sources({ pending: [first.pending] }), mint)).toEqual({ kind: "folder", id: first.id, path: "b.mov", pending: first.pending });
    folders.register(first.pending, by);
    expect(folders.list()).toEqual([{ id: first.id, root: join(base, "home", "shoot"), rootKey: folderKeyOf(join(base, "home", "shoot")), createdAt: now, createdBy: "local:console" }]);
    expect(chooseRoot(file("home", "shoot", "b.mov"), sources(), mint)).toEqual({ kind: "folder", id: first.id, path: "b.mov" });
    expect(chooseRoot(file("home", "shoot", "sub", "c.mov"), sources(), mint)).toEqual({ kind: "folder", id: first.id, path: "sub/c.mov" });
    // A file above it gets a folder of its own; the deeper one keeps its files.
    const above = chooseRoot(file("home", "d.mov"), sources(), mint);
    expect(above).toMatchObject({ kind: "folder", path: "d.mov", pending: { root: join(base, "home") } });
    if (above.kind !== "folder" || above.pending === undefined) throw new Error("a new folder");
    folders.register(above.pending, by);
    expect(chooseRoot(file("home", "shoot", "e.mov"), sources(), mint)).toEqual({ kind: "folder", id: first.id, path: "e.mov" });
    expect(chooseRoot(file("home", "other", "f.mov"), sources(), mint)).toEqual({ kind: "folder", id: above.id, path: "other/f.mov" });
  });

  test("the_deepest_root_wins_and_a_tie_goes_project_library_folder", () => {
    // A project inside a library, a library inside a project folder.
    const inLib = sources({ project: join(base, "lib", "film") });
    expect(chooseRoot(file("lib", "film", "a.png"), inLib, mint)).toEqual({ kind: "project", path: "a.png" });
    expect(chooseRoot(file("lib", "b.png"), inLib, mint)).toEqual({ kind: "library", id: LIB, path: "b.png" });
    const libInProject = sources({ libraries: [{ id: LIB, root: join(base, "film", "footage") }] });
    expect(chooseRoot(file("film", "footage", "c.mov"), libInProject, mint)).toEqual({ kind: "library", id: LIB, path: "c.mov" });
    // Ties.
    const same = join(base, "same");
    const tie = sources({ project: same, libraries: [{ id: LIB, root: same }], folders: [{ id: "01jf0000000000000000000099", root: same }] });
    expect(chooseRoot(file("same", "d.mov"), tie, mint)).toEqual({ kind: "project", path: "d.mov" });
    expect(chooseRoot(file("same", "d.mov"), { ...tie, project: join(base, "film") }, mint)).toEqual({ kind: "library", id: LIB, path: "d.mov" });
  });

  test("a_folder_inside_a_library_added_later_keeps_its_rows", async () => {
    const shoot = chooseRoot(file("vol", "shoot", "take.mov"), sources(), mint);
    if (shoot.kind !== "folder" || shoot.pending === undefined) throw new Error("a new folder");
    folders.register(shoot.pending, by);
    const before = folders.list();
    // A library around the linked folder is not an overlap.
    const registry = new Registry(store, { serverData: join(base, "data") });
    const lib = await Effect.runPromise(registry.add({ root: join(base, "vol") }, by));
    expect(folders.list()).toEqual(before);
    const withLib = sources({ libraries: registry.list() });
    expect(chooseRoot(file("vol", "shoot", "next.mov"), withLib, mint)).toEqual({ kind: "folder", id: shoot.id, path: "next.mov" });
    expect(chooseRoot(file("vol", "other.mov"), withLib, mint)).toEqual({ kind: "library", id: lib.id, path: "other.mov" });
  });

  test("a_path_the_grammar_refuses_falls_back_to_a_folder_at_the_parent", () => {
    expect(locationPathProblem("a/b.mov")).toBeUndefined();
    expect(locationPathProblem("é/ß.mov")).toBeUndefined();
    // A surrogate pair is one character; a lone surrogate is no UTF-8 (fin-core's paths are `str`).
    expect(locationPathProblem("a/\u{1F3AC}.mov")).toBeUndefined();
    for (const p of ["a\uD800b.mov", "a/\uDC00.mov", "\uDFFF"]) expect(locationPathProblem(p), JSON.stringify(p)).toBe("notUtf8");
    for (const [p, why] of [["", "empty"], ["a\\b", "backslash"], ["a\u0007b", "control"], ["/a", "absolute"], ["C:a", "drivePrefix"], ["a//b", "emptyComponent"], ["a/../b", "dotComponent"], ["x".repeat(4097), "tooLong"]] as const) {
      expect(locationPathProblem(p), p).toBe(why);
    }
    if (WIN) return;
    // A folder name with a `\` (legal on Linux and macOS) below the project folder.
    const c = chooseRoot(file("film", "a\\b", "c.mov"), sources(), mint);
    expect(c).toMatchObject({ kind: "folder", path: "c.mov", pending: { root: join(base, "film", "a\\b") } });
    // A file name the grammar refuses has no location at all.
    let e: unknown;
    try {
      chooseRoot(file("film", "bad\u0007.mov"), sources(), mint);
    } catch (x) {
      e = x;
    }
    expect(e).toBeInstanceOf(FinError);
    expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field: "path", reason: "control" } });
  });

  test("windows_roots_compare_case_exact_as_realpath_spells_them", () => {
    // Review of batch 2, blocker 3: NTFS directories may be case-sensitive, so `C:\\Shoot` and
    // `C:\\shoot` can be two folders. Every side is a native real path (true case), so a root
    // holds a file only when the file's real path starts with the root's, case and all.
    const s: RootSources = { project: "C:\\Film", libraries: [{ id: LIB, root: "C:\\Shoot" }], folders: [] };
    expect(chooseRoot("C:\\Shoot\\day1\\take.mov", s, mint, true)).toEqual({ kind: "library", id: LIB, path: "day1/take.mov" });
    const other = chooseRoot("C:\\shoot\\take.mov", s, mint, true);
    expect(other).toMatchObject({ kind: "folder", path: "take.mov", pending: { root: "C:\\shoot" } });
    // `/` and `\\` are one separator there.
    expect(chooseRoot("C:/Film/media/a.png", s, mint, true)).toEqual({ kind: "project", path: "media/a.png" });
  });

  test("windows_drive_letter_case_is_not_a_component", () => {
    // Second review of batch 2, blocker 2: libuv's realpath spells a drive letter in either
    // case, so `c:` and `C:` are one drive; the components after it still compare case-exact.
    const s: RootSources = { project: "c:\\Film", libraries: [{ id: LIB, root: "C:\\Shoot" }], folders: [] };
    expect(chooseRoot("c:\\Shoot\\take.mov", s, mint, true)).toEqual({ kind: "library", id: LIB, path: "take.mov" });
    expect(chooseRoot("C:\\Film\\media\\a.png", s, mint, true)).toEqual({ kind: "project", path: "media/a.png" });
    expect(chooseRoot("c:\\shoot\\take.mov", s, mint, true)).toMatchObject({ kind: "folder", pending: { root: "c:\\shoot" } });
  });

  test("live_sources_read_only_the_roots_a_stale_spelling_could_name", async () => {
    // Second review of batch 2, blocker 2: a root is stored as it was spelled when it was
    // registered; a volume that ignores case (or normalisation) may spell it otherwise now. Each
    // root that could hold the file in some spelling is read again (its real path now); one that
    // cannot be read is skipped; the rest are left unread (an offline share is never touched).
    const read: string[] = [];
    const now: Record<string, string> = { "/m/Shoot": "/m/shoot", "/m/Other": "/elsewhere/other", "/m/Lib": "/m/lib", "/m/shoot/Cafe\u0301": "/m/shoot/Caf\u00e9" };
    const real = async (p: string): Promise<string> => {
      read.push(p);
      const r = now[p];
      if (r === undefined) throw new Error("ENOENT");
      return r;
    };
    const s: RootSources = {
      project: "/p",
      libraries: [
        { id: LIB, root: "/m/Lib" },
        { id: "01jd0000000000000000000002", root: "/offline/share" },
      ],
      folders: [
        { id: "01jf0000000000000000000001", root: "/m/Shoot" },
        { id: "01jf0000000000000000000002", root: "/m/Other" },
        { id: "01jf0000000000000000000003", root: "/m/Gone" },
      ],
      pending: [{ id: "01jf0000000000000000000004", root: "/m/shoot/Cafe\u0301" }],
    };
    const live = await liveSources("/m/shoot/Caf\u00e9/a.mov", s, real, false);
    expect(read.sort()).toEqual(["/m/Shoot", "/m/shoot/Cafe\u0301"]);
    expect(live).toEqual({ project: "/p", libraries: [], folders: [{ id: "01jf0000000000000000000001", root: "/m/shoot" }], pending: [{ id: "01jf0000000000000000000004", root: "/m/shoot/Caf\u00e9" }] });
    expect(chooseRoot("/m/shoot/Caf\u00e9/a.mov", live, mint, false)).toEqual({ kind: "folder", id: "01jf0000000000000000000004", path: "a.mov", pending: live.pending![0] });
    // One that now resolves elsewhere holds nothing; each spelling is read once per call.
    read.length = 0;
    const twice: RootSources = { ...s, libraries: [{ id: LIB, root: "/m/Other" }], folders: [{ id: "01jf0000000000000000000002", root: "/m/Other" }], pending: [] };
    const elsewhere = await liveSources("/m/other/a.mov", twice, real, false);
    expect(elsewhere).toEqual({ ...twice, libraries: [{ id: LIB, root: "/elsewhere/other" }], folders: [{ id: "01jf0000000000000000000002", root: "/elsewhere/other" }] });
    expect(read).toEqual(["/m/Other"]);
    expect(chooseRoot("/m/other/a.mov", elsewhere, mint, false)).toMatchObject({ kind: "folder", path: "a.mov", pending: { root: "/m/other" } });
  });

  test("roots_json_for_fin_node", () => {
    folders.register({ id: "01jf0000000000000000000001", root: join(base, "shoot") }, by);
    expect(rootsOf({ project: "/p", libraries: [{ id: LIB, root: "/l" }], folders: folders.list() })).toEqual({
      project: "/p",
      libraries: { [LIB]: "/l" },
      folders: { "01jf0000000000000000000001": join(base, "shoot") },
    });
  });
});

describe("linked folders (Task 7.3: media.folder.map)", () => {
  const run = <A>(e: Effect.Effect<A, FinError>): Promise<A> => Effect.runPromise(e);
  const failure = (e: Effect.Effect<unknown, FinError>): Promise<FinError> => Effect.runPromise(Effect.flip(e));

  test("maps_an_id_and_remaps_it_as_a_unit", async () => {
    const id = "01JF0000000000000000000007";
    const shoot = join(base, "here", "shoot");
    mkdirSync(shoot, { recursive: true });
    // Another machine's id, given in either case, kept lower-case.
    expect(await run(folders.map({ id, root: shoot }, by))).toEqual({ id: id.toLowerCase(), root: shoot, rootKey: folderKeyOf(shoot), createdAt: now, createdBy: "local:console" });
    const moved = join(base, "moved");
    mkdirSync(moved);
    now += 5;
    expect(await run(folders.map({ id: id.toLowerCase(), root: moved }, by))).toMatchObject({ id: id.toLowerCase(), root: moved, createdAt: 1_000_000 });
    expect(folders.list().map((f) => f.root)).toEqual([moved]);
    // The handler answers the folder as mapped.
    expect(await run(mediaFolderMap(folders, { id, root: shoot }, by))).toEqual({ folder: { id: id.toLowerCase(), root: shoot } });
    expect(await run(mediaFolderMap(folders, { id, root: moved }, by))).toEqual({ folder: { id: id.toLowerCase(), root: moved } });
    // Mints nothing on its own: a probe's pending folder of the same id is kept as mapped.
    folders.register({ id: id.toLowerCase(), root: shoot }, by);
    expect(folders.get(id.toLowerCase())?.root).toBe(moved);
  });

  test("a_map_or_a_move_is_audited_with_the_folder_id_alone (#641)", async () => {
    const rows: AuditInput[] = [];
    let changed = 0;
    const audited = new LinkedFolders(store.db, () => now, () => void (changed += 1), { append: (r) => void rows.push(r) });
    const id = "01JF0000000000000000000009";
    const shoot = join(base, "shoot");
    const moved = join(base, "moved");
    mkdirSync(shoot);
    mkdirSync(moved);
    await run(audited.map({ id, root: shoot }, by));
    expect(changed).toBe(1);
    // The same folder again changes nothing: no row, and the engines are not told the roots changed.
    await run(audited.map({ id, root: shoot }, by));
    expect(changed).toBe(1);
    await run(audited.map({ id, root: moved }, by));
    expect(changed).toBe(2);
    // A refusal writes nothing; neither does a probe's registration (no owner's act).
    await failure(audited.map({ id, root: join(base, "missing") }, by));
    audited.register({ id: "01jf0000000000000000000010", root: join(base, "away") }, by);
    const folderId = id.toLowerCase();
    expect(rows).toEqual([
      { kind: "media.folder.map", principal: by, outcome: "ok", details: { folderId } },
      { kind: "media.folder.map", principal: by, outcome: "ok", details: { folderId, moved: true } },
    ]);
    for (const r of rows) expect(auditDetailsValid(r.kind, r.details)).toBe(true);
    expect(JSON.stringify(rows)).not.toContain(base);
  });

  test("register_keeps_one_folder_per_directory", () => {
    // Review of batch 2, B1: a linked folder is relinked as a unit, so one directory maps to
    // exactly one; a second id at a registered root is refused with the id that holds it.
    const shoot = join(base, "shoot");
    expect(folders.register({ id: "01jf0000000000000000000011", root: shoot }, by)).toBe("added");
    expect(folders.register({ id: "01jf0000000000000000000011", root: shoot }, by)).toBe("known");
    expect(folders.register({ id: "01jf0000000000000000000012", root: `${shoot}/` }, by)).toEqual({ taken: "01jf0000000000000000000011" });
    expect(folders.register({ id: "01jf0000000000000000000013", root: join(shoot, "sub") }, by)).toBe("added");
    expect(folders.list().map((f) => f.id)).toEqual(["01jf0000000000000000000011", "01jf0000000000000000000013"]);
  });

  test("refuses_what_cannot_be_a_folder", async () => {
    const f = file("x.mov");
    for (const [req, field, reason] of [
      [{ id: "nope", root: base }, "id", "notUlid"],
      [{ id: "01jf0000000000000000000001", root: "rel/dir" }, "root", "relative"],
      [{ id: "01jf0000000000000000000001", root: join(base, "missing") }, "root", "notFound"],
      [{ id: "01jf0000000000000000000001", root: f }, "root", "notDirectory"],
    ] as const) {
      expect(await failure(folders.map(req, by)), `${field} ${reason}`).toMatchObject({ code: "INVALID_REQUEST", details: { field, reason } });
    }
    expect(folders.list()).toEqual([]);
  });

  test("a_new_id_is_a_lowercase_ulid", () => {
    const c = chooseRoot(file("away", "a.mov"), sources());
    expect(c.kind === "folder" && isUlid(c.id) && c.id === c.id.toLowerCase()).toBe(true);
  });
});

// Arch-schema9 Task 9: where a location leads in TypeScript (the chain's reach, a reprobe, a
// feed's codec), the libraries an open project holds by the ids its locations name (point 5),
// and every change of the roots told to the open engines (`Engine.setRoots`).
describe("consumers of a location (Task 9)", () => {
  const roots: Roots = { project: "/p", libraries: { [LIB]: "/nas/lib" }, folders: { "01jf0000000000000000000001": "/home/shoot" } };

  test("location_path_under_each_root", () => {
    expect(locationPath(roots, { root: { kind: "project" }, path: "media/a.mov" })).toBe(join("/p", "media/a.mov"));
    expect(locationPath(roots, { root: { kind: "library", id: LIB }, path: "day 1/b.mov" })).toBe(join("/nas/lib", "day 1/b.mov"));
    expect(locationPath(roots, { root: { kind: "folder", id: "01jf0000000000000000000001" }, path: "c.mov" })).toBe(join("/home/shoot", "c.mov"));
    // Schema 8's string from the project folder, absolute or relative.
    expect(locationPath(roots, { root: { kind: "legacy" }, path: "/abs/d.mov" })).toBe("/abs/d.mov");
    expect(locationPath(roots, { root: { kind: "legacy" }, path: "../e.mov" })).toBe(join("/p", "../e.mov"));
    // An unmapped root, a path the grammar refuses, an inherited key and no location lead nowhere.
    expect(locationPath(roots, { root: { kind: "library", id: "01jd00000000000000000000zz" }, path: "x.mov" })).toBeUndefined();
    expect(locationPath(roots, { root: { kind: "folder", id: "constructor" }, path: "x.mov" })).toBeUndefined();
    expect(locationPath(roots, { root: { kind: "project" }, path: "../x.mov" })).toBeUndefined();
    expect(locationPath(roots, { path: "x.mov" })).toBeUndefined();
    expect(assetPath({ kind: "media", path: "/old/x.mov" }, roots)).toBeUndefined();
    expect(locationOf({ kind: "folder", id: "01jf0000000000000000000001", path: "c.mov" })).toEqual({ root: { kind: "folder", id: "01jf0000000000000000000001" }, path: "c.mov" });
    expect(locationOf({ kind: "project", path: "a.mov" })).toEqual({ root: { kind: "project" }, path: "a.mov" });
  });

  test("an_unmapped_asset_is_offline", async () => {
    const source = { dirOf: () => "/p", rootsOf: () => roots };
    const a = { location: { root: { kind: "library", id: "01jd00000000000000000000zz" }, path: "x.mov" } };
    expect(await Effect.runPromise(Effect.flip(assetFile(source, "P", "a1", a)))).toMatchObject({ code: "ORIGINALS_MISSING", details: { asset: "a1", reason: "unmapped", root: { kind: "library" } } });
    expect(await Effect.runPromise(assetFile({ dirOf: () => "/q" }, "P", "a1", { location: { root: { kind: "project" }, path: "y.mov" } }))).toBe(join("/q", "y.mov"));
  });

  test("an_unknown_root_kind_leads_nowhere", () => {
    // Review of batch 2, item 2: only `folder` reads the linked folders; a kind this server does
    // not know is unmapped, never a folder of the same id.
    expect(locationPath(roots, { root: { kind: "remote", id: "01jf0000000000000000000001" }, path: "c.mov" })).toBeUndefined();
    expect(locationPath(roots, { root: { kind: "Folder", id: "01jf0000000000000000000001" }, path: "c.mov" })).toBeUndefined();
  });

  test("a_path_the_grammar_refuses_is_an_invalid_op_not_offline", async () => {
    // Review of batch 2, item 3: such a location is a bad record, not an unmapped root.
    const source = { dirOf: () => "/p", rootsOf: () => roots };
    for (const [root, path, reason] of [[{ kind: "project" }, "../x.mov", "dotComponent"], [{ kind: "folder", id: "01jf0000000000000000000001" }, "CON.mov", "reservedName"], [{ kind: "library", id: "01jd00000000000000000000zz" }, "ab:c", "colon"]] as const) {
      const e = await Effect.runPromise(Effect.flip(assetFile(source, "P", "a1", { location: { root, path } })));
      expect(e, path).toMatchObject({ code: "INVALID_OP", details: { asset: "a1", field: "location.path", reason } });
      // The fix per reason, as fin-core's (`asset_location.rs` `invalid`): a name to rename, or a path to give.
      expect(e.fix, path).toMatch(reason === "dotComponent" ? /^give a path relative to the root/ : /^rename the file or folder: a name may not hold/);
    }
    for (const reason of ["colon", "windowsChar", "trailingDotOrSpace", "reservedName"]) expect(locationPathFix(reason)).toMatch(/^rename the file or folder/);
    for (const reason of ["empty", "absolute", "backslash", "control", "tooLong"]) expect(locationPathFix(reason)).toMatch(/^give a path relative to the root, its components joined by `\/`, without `.`, `..`, `\\` or control characters$/);
  });

  test("hold_libraries_holds_the_named_library", async () => {
    const other = "01jd00000000000000000000bb";
    const assets = {
      a: { location: { root: { kind: "library", id: LIB }, path: "x.mov" } },
      b: { location: { root: { kind: "library", id: LIB }, path: "y.mov" } },
      c: { location: { root: { kind: "library", id: other }, path: "z.mov" } },
      e: { location: { root: { kind: "project" }, path: "p.mov" } },
    };
    expect(libraryIdsOf(assets)).toEqual([LIB, other]);
    const held: string[][] = [];
    let released = 0;
    const engine = { projectId: "P", snapshot: async () => JSON.stringify({ project: { assets } }) } as unknown as OpenProject["engine"];
    const p = { engine } as OpenProject;
    holdLibraries(p, (ids) => (held.push([...ids]), { release: () => void (released += 1) }));
    await new Promise((r) => setTimeout(r, 0));
    expect(held).toEqual([[LIB, other]]);
    p.release?.();
    expect(released).toBe(1);
  });

  test.skipIf(WIN)("hold_libraries_holds_a_library_a_legacy_path_lies_in", async () => {
    // Review of batch 2, item 5: a schema-8 asset's path is not upcast to a library root, but
    // its file is still in the library's folder: the library is held while the project is open.
    const second = "01jd00000000000000000000cc";
    const libs = { [LIB]: "/nas/lib", [second]: "/p/footage" };
    const assets = {
      d: { location: { root: { kind: "legacy" }, path: "/nas/lib/day 1/old.mov" } },
      // Relative to the project folder.
      f: { location: { root: { kind: "legacy" }, path: "footage/a.mov" } },
      // A sibling folder that shares the root's prefix, and the root itself, hold nothing.
      g: { location: { root: { kind: "legacy" }, path: "/nas/library/x.mov" } },
      h: { location: { root: { kind: "legacy" }, path: "/nas/lib" } },
    };
    expect(libraryIdsOf(assets, libs, "/p")).toEqual([LIB, second]);
    expect(libraryIdsOf({ g: assets.g, h: assets.h }, libs, "/p")).toEqual([]);
    const held: string[][] = [];
    const engine = { projectId: "P", snapshot: async () => JSON.stringify({ project: { assets } }) } as unknown as OpenProject["engine"];
    holdLibraries({ engine, dir: "/p" } as OpenProject, (ids) => (held.push([...ids]), { release: () => undefined }), () => ({ libraries: libs, folders: {} }));
    await new Promise((r) => setTimeout(r, 0));
    expect(held).toEqual([[LIB, second]]);
  });

  test("set_roots_follows_every_change", async () => {
    const told: string[] = [];
    const p = { dir: "/p", engine: { setRoots: async (json: string) => (told.push(json), "null") } } as unknown as OpenProject;
    let dirs: RootDirs = { libraries: {}, folders: {} };
    pushRoots(p, () => dirs);
    dirs = { libraries: { [LIB]: "/nas/lib" }, folders: {} };
    pushRoots(p, () => dirs);
    expect(told.map((j) => JSON.parse(j))).toEqual([projectRoots("/p"), { project: "/p", libraries: { [LIB]: "/nas/lib" }, folders: {} }]);
    expect(rootsFor("/p", undefined)).toEqual(projectRoots("/p"));
    // A library added or removed, a linked folder registered or mapped: each listener is told.
    let changes = 0;
    const changing = new LinkedFolders(store.db, () => now, () => void (changes += 1));
    changing.register({ id: "01jf0000000000000000000002", root: join(base, "a") }, by);
    changing.register({ id: "01jf0000000000000000000002", root: join(base, "a") }, by);
    expect(changes).toBe(1);
    mkdirSync(join(base, "b"));
    await Effect.runPromise(changing.map({ id: "01jf0000000000000000000002", root: join(base, "b") }, by));
    expect(changes).toBe(2);
    const lib = join(base, "lib");
    mkdirSync(lib);
    const registry = new Registry(store, { serverData: join(base, "data") });
    let libs = 0;
    registry.onRootsChanged(() => void (libs += 1));
    const row = await Effect.runPromise(registry.add({ root: lib }, by));
    await Effect.runPromise(registry.remove(row.id, by));
    expect(libs).toBe(2);
  });
});
