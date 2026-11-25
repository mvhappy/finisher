// #543: every chain resolver canonicalises a path through its real path read as bytes. Node's
// string `realpath` reads a raw byte (Linux) as U+FFFD, so a link to `a<0xff>/…` would answer
// `a<U+FFFD>/…`, a sibling, and pass roots that hold the sibling while a reader follows the link
// out of them. Such a path is checked as inside no root: a caller with roots is refused it as out
// of reach (`PATH_NOT_ALLOWED`, #503: nothing of where a link leads), and a caller in reach gets
// `INVALID_REQUEST {field, reason: "notUtf8"}`; it is never used.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, type Principal, type RpcRule, ruleOf, WORKSPACE_DIR } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { PathReach } from "../src/agent/reach.ts";
import { authorize } from "../src/chain/authorize.ts";
import { type ChainProjects, isUnspellable, resolve, type Resolved, rootsOf } from "../src/chain/resolve.ts";
import { resolveThroughLinks } from "../src/fs-links.ts";
import { LOCAL } from "../src/principal.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const P = "01pppppppppppppppppppppppp";
const agent: Principal = { kind: "agent", id: "01agent000000000000000000a", scopes: ["project.read", "project.write"], projects: [A], branches: "*", human: false };
const device = (): Principal => ({ kind: "device", id: "01device00000000000000000a", scopes: ["project.read", "project.write", "project.create"], projects: "*", branches: "*", human: true }) as Principal;

let tmp: string;
/** `a<0xff>`: a folder whose name is not UTF-8. */
let raw: Buffer;
/** `a<U+FFFD>`: the folder a lossy `realpath` of `raw` names. */
let sibling: string;
/** A link to `raw`, with a well-formed name. */
let link: string;
let roots: string[] = [];
let recorded: string | undefined;

const deps = (): ChainProjects => ({
  isOpen: (id) => id === A,
  dirOf: (id) => (id === A ? join(tmp, "project") : undefined),
  indexedDirOf: (id) => (id === P ? recorded : undefined),
  resolveBranch: () => Effect.succeed("main"),
  branches: () => Effect.succeed([]),
  allowedRoots: () => Effect.succeed(roots),
});

const rule = (...names: NonNullable<RpcRule["resolve"]>): RpcRule => ({ scopes: [], resolve: names }) as unknown as RpcRule;
const resolved = (r: RpcRule, payload: unknown): Promise<Resolved> => Effect.runPromise(resolve(r, payload, deps(), { principal: agent }));
/** Resolved as `principal` and authorised: the refusal, or `undefined` when the call passes. */
const authorised = (tag: string, principal: Principal, payload: unknown): Promise<FinError | undefined> =>
  Effect.runPromise(
    Effect.flatMap(resolve(ruleOf(tag as never), payload, deps(), { principal }), (r) => authorize(tag as never, principal, payload, r, deps())).pipe(
      Effect.match({ onFailure: (e) => e, onSuccess: () => undefined }),
    ),
  );
const notUtf8 = (field: string) => ({ code: "INVALID_REQUEST", details: { field, reason: "notUtf8" } });

beforeEach(() => {
  tmp = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-chain-utf8-")));
  mkdirSync(join(tmp, "project"));
  raw = Buffer.concat([Buffer.from(join(tmp, "a")), Buffer.from([0xff])]);
  sibling = join(tmp, "a�");
  link = join(tmp, "link");
  roots = [];
  recorded = undefined;
});

afterEach(() => {
  rmSync(tmp, { recursive: true, force: true });
});

describe.skipIf(process.platform !== "linux")("a path with no UTF-8 spelling is inside no root (#543)", () => {
  beforeEach(() => {
    mkdirSync(raw);
    mkdirSync(Buffer.concat([raw, Buffer.from("/inner")]));
    mkdirSync(sibling);
    mkdirSync(join(sibling, "inner"));
    symlinkSync(raw, link);
  });

  test("each_path_resolver_checks_it_as_inside_no_root_and_refuses_it_after_reach_by_its_field", async () => {
    const at = join(link, "inner");
    const cases: Array<[RpcRule, unknown, string]> = [
      [rule("createDir"), { dir: join(at, "New") }, "dir"],
      [rule("openDir"), { dir: at }, "dir"],
      [rule("probePath"), { projectId: A, path: join(at, "clip.mov") }, "path"],
      [rule("importDir"), { projectId: A, importDir: at }, "importDir"],
      [rule("outDir"), { projectId: A, out: at }, "out"],
      [rule("outFile"), { projectId: A, out: join(at, "film.mp4") }, "out"],
      [rule("txPaths"), { projectId: A, tx: { ops: [{ op: "asset.add", path: join(at, "clip.mov") }] } }, "tx.ops"],
      [rule("libraryRoot"), { root: at }, "root"],
      [rule("folderRoot"), { id: "x", root: at }, "root"],
      [rule("registryPaths"), { cfg: { path: at } }, "cfg.path"],
      [rule("registryPaths"), { cfg: {}, root: { kind: "file", path: join(at, "r.json") } }, "root.path"],
    ];
    for (const [r, payload, field] of cases) {
      const got = await resolved(r, payload);
      expect(got.afterReach, field).toMatchObject(notUtf8(field));
      const checked = [...got.paths, ...(got.openDir === undefined ? [] : [got.openDir])];
      expect(checked.length, field).toBeGreaterThan(0);
      // Never the lossy spelling (the sibling), never a library row to look up.
      for (const p of checked) expect(isUnspellable(p), field).toBe(true);
      expect(got.probePaths, field).toEqual([]);
    }
  });

  test("a_dangling_link_whose_target_is_not_utf8_is_refused_as_out", async () => {
    const dangling = join(tmp, "project", "dangling.mp4");
    symlinkSync(Buffer.concat([raw, Buffer.from("/new.mp4")]), dangling);
    expect((await resolved(rule("outFile"), { projectId: A, out: dangling })).afterReach).toMatchObject(notUtf8("out"));
    // The writer's own resolution (no `utf8`) is unchanged.
    expect(await resolveThroughLinks(dangling)).toBe(join(sibling, "new.mp4"));
  });

  test("its_well_formed_sibling_still_resolves", async () => {
    const r = await resolved(rule("probePath"), { projectId: A, path: join(sibling, "inner", "clip.mov") });
    expect(r.paths).toEqual([join(sibling, "inner", "clip.mov")]);
    expect(r.afterReach).toBeUndefined();
  });

  test("a_caller_with_roots_is_refused_it_as_out_of_reach_one_in_reach_as_not_utf8", async () => {
    roots = [sibling];
    const payload = { dir: join(link, "inner", "New"), name: "N", rate: "30" };
    // The lossy spelling is inside the device's roots; the bytes are not: refused, and as any
    // path out of reach (#503), never as notUtf8.
    const refused = await authorised("project.create", device(), payload);
    expect(refused?.code).toBe("PATH_NOT_ALLOWED");
    expect(JSON.stringify(refused)).not.toContain("�");
    // The sibling itself is in reach.
    expect(await authorised("project.create", device(), { ...payload, dir: join(sibling, "inner", "New") })).toBeUndefined();
    // A caller with no roots reaches every path: told why.
    expect(await authorised("project.create", LOCAL, payload)).toMatchObject(notUtf8("dir"));
  });

  test("a_device_reopening_a_project_whose_recorded_folder_has_no_utf8_spelling_is_refused", async () => {
    roots = [sibling];
    mkdirSync(Buffer.concat([raw, Buffer.from("/proj")]));
    // Recorded inside the roots, then replaced by a link to the raw-byte folder: a lossy
    // `realpath` answers the recorded spelling (inside), the bytes are outside.
    recorded = join(sibling, "proj");
    symlinkSync(Buffer.concat([raw, Buffer.from("/proj")]), recorded);
    expect((await authorised("project.status", device(), { projectId: P }))?.code).toBe("PATH_NOT_ALLOWED");
    // A recorded folder that really is inside passes.
    rmSync(recorded);
    mkdirSync(recorded);
    expect(await authorised("project.status", device(), { projectId: P })).toBeUndefined();
  });

  test("a_root_with_no_utf8_spelling_is_no_root", async () => {
    roots = [link, sibling];
    expect(await Effect.runPromise(rootsOf(device(), deps()))).toEqual([sibling]);
    // An agent session's libraries too (`PathReach`).
    const session = { id: agent.id, projectId: A } as never;
    const reach = new PathReach({ get: (id) => (id === agent.id ? session : undefined), recordTx: () => undefined }, deps(), () => Effect.succeed([link, sibling]));
    expect(await reach.roots(agent, A)).toEqual([join(tmp, "project"), join(tmp, "project", "workspace", agent.id), sibling]);
  });

  // Review round 2: a folder above the sent file with no UTF-8 spelling does not hide a link in
  // the workspace to a file outside it (placing it loops: the commit refuses `workspaceAsset`).
  test("a_workspace_link_below_a_folder_with_no_utf8_spelling_is_still_refused_when_placed", async () => {
    const ws = join(tmp, "project", WORKSPACE_DIR);
    mkdirSync(ws);
    symlinkSync(raw, join(ws, "sub"));
    const outside = join(tmp, "outside.txt");
    writeFileSync(outside, "x");
    symlinkSync(outside, Buffer.concat([raw, Buffer.from("/link")]));
    const got = await resolved(rule("probePath"), { projectId: A, path: join(ws, "sub", "link"), place: true });
    expect(got.paths).toEqual([outside]);
    expect(got.afterReach).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "workspaceLink" } });
  });

  test("a_project_opened_by_id_whose_recorded_folder_has_no_utf8_spelling_is_refused_as_projectId", async () => {
    recorded = join(link, "inner");
    const got = await Effect.runPromise(resolve(ruleOf("project.open"), { projectId: P }, deps(), { principal: LOCAL }));
    expect(got.afterReach).toMatchObject(notUtf8("projectId"));
    expect(got.openDirShown).toBe(recorded);
  });
});
