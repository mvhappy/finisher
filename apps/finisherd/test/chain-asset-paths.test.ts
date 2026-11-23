// 6E Task 24 (Batch I's precondition): an agent or MCP principal cannot get a file outside its
// roots recorded as an asset, neither by probing it nor by committing an `asset.add` (or, once
// 7G Task 9 lands, an `asset.update`) that names it directly. The roots are a probe's: the
// committing project's folder (with its `workspace/`), the library roots the session's project
// references (`extraRoots`) and a catalogued library row the principal reaches. People and
// `local` have no roots and add files from anywhere. Arch D40 (plan arch-schema9 Task 9): an op
// names its file by `location`, resolved under the project folder and the server's libraries and
// linked folders (`assetRoots`) before it is checked; a root with no folder here is inside none.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal, Scope } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { type ChainDeps, withChain } from "../src/chain/chain.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { Connections } from "../src/connections.ts";
import type { Audit } from "../src/control/audit.ts";
import type { CataloguedFile } from "../src/library/reach.ts";
import { CONSOLE, LOCAL } from "../src/principal.ts";

const A = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const LIB = "01jd0000000000000000000001";
const SSH = "01jf0000000000000000000001";
const CATALOGUE = "01jf0000000000000000000002";
const MINT: Scope[] = ["server.read", "project.read", "project.write", "jobs.read", "jobs.submit", "library.read", "library.scan"];
const agent = (): Principal => ({ kind: "agent", id: "01agent000000000000000000a", scopes: MINT, projects: [A], branches: "*", human: false });
const mcp = (): Principal => ({ ...agent(), kind: "mcp", id: "01mcp00000000000000000000a" });

let tmp: string;
let dirA: string;
let libRoot: string;
let catalogued: string;
let outside: string;
let linked = true;

const projects: ChainProjects = {
  isOpen: (id) => id === A,
  dirOf: (id) => (id === A ? dirA : undefined),
  resolveBranch: (_p, ref) => Effect.succeed(ref),
  // `main` is protected for agents; each credential writes a branch of its own.
  branches: () =>
    Effect.succeed([
      { id: "main", createdBy: "user" },
      { id: "br5", createdBy: "agent:01agent000000000000000000a" },
      { id: "br6", createdBy: "mcp:01mcp00000000000000000000a" },
    ]),
  // One catalogued file in a library whose root the project does not reference (5D Decision 47).
  libraryFile: (path) => Effect.succeed(path === catalogued ? ({ library: "lib1", root: join(tmp, "catalogue") } as CataloguedFile) : undefined),
  // The server's roots: the library, and linked folders at `~/.ssh` and at the catalogue's folder.
  assetRoots: () => ({ libraries: { [LIB]: libRoot }, folders: { [SSH]: join(tmp, "home", ".ssh"), [CATALOGUE]: join(tmp, "catalogue") } }),
};

/** A chain over recording `asset.probe` and `tx.commit` handlers; the agent session's project references `libRoot`. */
function harness(principal: Principal) {
  const seen: Array<{ tag: string; payload: unknown }> = [];
  const connections = new Connections("socket", () => "/sd/run/fin.sock");
  connections.attach(1, { close() {}, closeAfterReply() {}, terminate() {} });
  connections.get(1)!.principal = principal;
  const unary = (tag: string) => (payload: unknown) => Effect.sync(() => (seen.push({ tag, payload }), { ok: true }));
  const deps: ChainDeps = {
    connections,
    projects,
    audit: { append: () => undefined } as unknown as Audit,
    hooks: { extraRoots: (p) => Effect.succeed(p.kind === "agent" || p.kind === "mcp" ? [libRoot] : []) },
  };
  const chained = withChain({ "asset.probe": unary("asset.probe"), "tx.commit": unary("tx.commit") }, deps) as unknown as Record<string, (p: unknown, o: unknown) => Effect.Effect<unknown, FinError>>;
  const call = (tag: string, payload: unknown) => Effect.runPromiseExit(chained[tag]!(payload, { client: { id: 1 }, headers: {} }));
  return { seen, call };
}

const failure = (exit: Exit.Exit<unknown, FinError>): FinError | undefined => (Exit.isSuccess(exit) ? undefined : (Exit.findErrorOption(exit) as { value?: FinError }).value);
const probe = (path: string) => ({ projectId: A, branch: "main", path });
type Loc = { readonly root: { readonly kind: string; readonly id?: string }; readonly path: string };
const proj = (path: string): Loc => ({ root: { kind: "project" }, path });
const below = (kind: "library" | "folder", id: string, path: string): Loc => ({ root: { kind, id }, path });
const FP = "fp2:" + "0".repeat(64);
const add = (location: Loc) => ({ op: "asset.add", id: "$a", kind: "image", location, fingerprint: FP, image: { width: 1, height: 1 } });
const update = (location: Loc) => ({ op: "asset.update", id: "a1", kind: "image", location, fingerprint: FP, image: { width: 1, height: 1 } });
/** The key file, below the linked folder at `~/.ssh`. */
const OUTSIDE = (): Loc => below("folder", SSH, "id_rsa");
let branch = "main";
const commit = (...ops: object[]) => ({ projectId: A, tx: { txId: "t1", branch, author: "a", ops } });

beforeAll(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "finisherd-asset-paths-")));
  dirA = join(tmp, "film");
  libRoot = join(tmp, "library");
  outside = join(tmp, "home", ".ssh", "id_rsa");
  catalogued = join(tmp, "catalogue", "take.mp4");
  for (const d of [join(dirA, "workspace"), libRoot, join(tmp, "home", ".ssh"), join(tmp, "catalogue")]) mkdirSync(d, { recursive: true });
  writeFileSync(join(dirA, "finisher.project.json"), JSON.stringify({ id: A, name: "n", schemaVersion: 1 }));
  for (const f of [join(dirA, "clip.mp4"), join(libRoot, "take.mp4"), outside, catalogued]) writeFileSync(f, "x");
  try {
    // A folder inside the project that is a link to a folder outside it (a junction on Windows).
    symlinkSync(join(tmp, "home", ".ssh"), join(dirA, "keys"), process.platform === "win32" ? "junction" : "dir");
  } catch {
    linked = false;
    console.warn("chain-asset-paths.test: cannot link a folder here; skipping the linked-folder case");
  }
});

afterAll(() => rmSync(tmp, { recursive: true, force: true }));

describe("an asset path outside a principal's roots (6E Task 24)", () => {
  // Pins the probe half, which `probePath` and the reach check already refuse.
  test("agent_probe_outside_roots_refused", async () => {
    const h = harness(agent());
    expect(failure(await h.call("asset.probe", probe(outside)))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { tag: "asset.probe", path: outside } });
    expect(h.seen).toEqual([]);
    expect(failure(await h.call("asset.probe", probe(join(libRoot, "take.mp4"))))).toBeUndefined();
    expect(failure(await h.call("asset.probe", probe(join(dirA, "clip.mp4"))))).toBeUndefined();
    for (const person of [CONSOLE, LOCAL]) expect(failure(await harness(person).call("asset.probe", probe(outside)))).toBeUndefined();
  });

  for (const [name, principal] of [
    ["agent_commit_asset_add_outside_roots_refused", agent],
    ["mcp_commit_asset_add_outside_roots_refused", mcp],
  ] as const) {
    test(name, async () => {
      branch = principal().kind === "agent" ? "br5" : "br6";
      const h = harness(principal());
      expect(failure(await h.call("tx.commit", commit(add(OUTSIDE()))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { tag: "tx.commit", path: outside } });
      // One op outside refuses the whole tx, wherever it is; nothing is committed.
      expect(failure(await h.call("tx.commit", commit(add(proj("clip.mp4")), add(OUTSIDE()))))?.code).toBe("PATH_NOT_ALLOWED");
      // A path the grammar refuses, a root with no folder here and a schema-8 path outside lead nowhere it may reach.
      expect(failure(await h.call("tx.commit", commit(add(proj("../home/.ssh/id_rsa")))))?.code).toBe("PATH_NOT_ALLOWED");
      expect(failure(await h.call("tx.commit", commit(add(below("folder", "01jf00000000000000000000zz", "clip.mp4"))))))?.toMatchObject({ code: "PATH_NOT_ALLOWED" });
      expect(failure(await h.call("tx.commit", commit(add({ root: { kind: "legacy" }, path: outside })))))?.toMatchObject({ code: "PATH_NOT_ALLOWED", details: { path: outside } });
      expect(h.seen).toEqual([]);
      // Inside: below the project's folder, below a referenced library, a catalogued library
      // row (below a linked folder). The model keeps each location as sent.
      const inside = [add(proj("clip.mp4")), add(below("library", LIB, "take.mp4")), add(below("folder", CATALOGUE, "take.mp4"))];
      expect(failure(await h.call("tx.commit", commit(...inside)))).toBeUndefined();
      expect((h.seen[0]!.payload as { tx: { ops: Array<{ location: Loc }> } }).tx.ops.map((o) => o.location)).toEqual(inside.map((o) => o.location));
    });
  }

  test("a_persons_commit_of_any_path_is_accepted", async () => {
    branch = "main";
    for (const person of [CONSOLE, LOCAL]) {
      const h = harness(person);
      expect(failure(await h.call("tx.commit", commit(add(OUTSIDE()))))).toBeUndefined();
      expect(h.seen).toHaveLength(1);
    }
  });

  test("agent_commit_asset_add_through_link_refused", async (ctx) => {
    if (!linked) return ctx.skip();
    branch = "br5";
    const h = harness(agent());
    // `keys/` is inside the project by name only: the path is checked canonical.
    expect(failure(await h.call("tx.commit", commit(add(proj("keys/id_rsa")))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { path: outside } });
    expect(failure(await h.call("tx.commit", commit(add({ root: { kind: "legacy" }, path: join(dirA, "keys", "id_rsa") })))))?.toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(h.seen).toEqual([]);
  });

  // `asset.update` (7G Task 9) is in `PATH_OPS` ahead of the op, so whichever lands second
  // needs no change here; the handlers are stubs, so the op need not exist yet.
  test("agent_commit_asset_update_outside_roots_refused", async () => {
    branch = "br5";
    const h = harness(agent());
    expect(failure(await h.call("tx.commit", commit(update(OUTSIDE()))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { tag: "tx.commit", path: outside } });
    expect(failure(await h.call("tx.commit", commit(update(proj("clip.mp4")))))).toBeUndefined();
  });
});

// 7G Task 10: a link in the workspace that leads out of it. The chain probes the file the link
// names, so the server would link that file while `fin` records the workspace path it sent, and
// the commit would refuse it (`workspaceAsset`, fix `fin asset add <the same path>`): a loop.
// A probe to place (`place: true`) of such a path is refused up front instead.
describe("a workspace link leading out of the workspace (7G Task 10)", () => {
  const ws = (...p: string[]) => join(dirA, "workspace", "s1", ...p);
  beforeAll(() => {
    mkdirSync(ws(), { recursive: true });
    symlinkSync(outside, ws("out.png"));
    symlinkSync(join(dirA, "clip.mp4"), ws("in-project.mp4"));
    symlinkSync(join(tmp, "home", ".ssh"), ws("d"));
    mkdirSync(join(dirA, "workspace", "s2"), { recursive: true });
    writeFileSync(join(dirA, "workspace", "s2", "own.png"), "x");
    symlinkSync(join(dirA, "workspace", "s2", "own.png"), ws("to-s2.png"));
  });
  const place = (path: string) => ({ ...probe(path), place: true });

  test("workspace_link_out_refused_to_place", async () => {
    for (const principal of [agent(), LOCAL]) {
      const h = harness(principal);
      for (const p of [ws("out.png"), ws("in-project.mp4"), ws("d", "id_rsa")]) {
        const e = failure(await h.call("asset.probe", place(p)));
        const d = e?.details as { path?: string; reason?: string } | undefined;
        expect([e?.code, d?.path, d?.reason], `${principal.kind} ${p}`).toEqual(["PATH_NOT_ALLOWED", p, "workspaceLink"]);
      }
      expect(h.seen, principal.kind).toEqual([]);
      // A link that stays in the workspace is placed from the file it names.
      expect(failure(await h.call("asset.probe", place(ws("to-s2.png"))))).toBeUndefined();
      expect((h.seen.at(-1)!.payload as { path: string }).path).toBe(join(dirA, "workspace", "s2", "own.png"));
    }
    // Without `place` a person's probe links any file, as before (its commit is refused later).
    expect(failure(await harness(LOCAL).call("asset.probe", probe(ws("out.png"))))).toBeUndefined();
  });
});
