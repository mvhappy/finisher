// 6E Task 24 (Batch I's precondition): an agent or MCP principal cannot get a file outside its
// roots recorded as an asset, neither by probing it nor by committing an `asset.add` (or, once
// 7G Task 9 lands, an `asset.update`) that names it directly. The roots are a probe's: the
// committing project's folder (with its `workspace/`), the library roots the session's project
// references (`extraRoots`) and a catalogued library row the principal reaches. People and
// `local` have no roots and add files from anywhere.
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
const add = (path: string) => ({ op: "asset.add", id: "$a", kind: "image", path, fingerprint: "fp1:x", image: { width: 1, height: 1 } });
const update = (path: string) => ({ op: "asset.update", id: "a1", kind: "image", path, fingerprint: "fp1:y", image: { width: 1, height: 1 } });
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
      expect(failure(await h.call("tx.commit", commit(add(outside))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { tag: "tx.commit", path: outside } });
      // One op outside refuses the whole tx, wherever it is; nothing is committed.
      expect(failure(await h.call("tx.commit", commit(add("clip.mp4"), add(outside))))?.code).toBe("PATH_NOT_ALLOWED");
      expect(failure(await h.call("tx.commit", commit(add("../home/.ssh/id_rsa"))))?.code).toBe("PATH_NOT_ALLOWED");
      expect(h.seen).toEqual([]);
      // Inside: relative to the project's folder, absolute under a referenced library root, a
      // catalogued library row. The model keeps each path as sent.
      const inside = [add("clip.mp4"), add(join(libRoot, "take.mp4")), add(catalogued)];
      expect(failure(await h.call("tx.commit", commit(...inside)))).toBeUndefined();
      expect((h.seen[0]!.payload as { tx: { ops: Array<{ path: string }> } }).tx.ops.map((o) => o.path)).toEqual(["clip.mp4", join(libRoot, "take.mp4"), catalogued]);
    });
  }

  test("a_persons_commit_of_any_path_is_accepted", async () => {
    branch = "main";
    for (const person of [CONSOLE, LOCAL]) {
      const h = harness(person);
      expect(failure(await h.call("tx.commit", commit(add(outside))))).toBeUndefined();
      expect(h.seen).toHaveLength(1);
    }
  });

  test("agent_commit_asset_add_through_link_refused", async (ctx) => {
    if (!linked) return ctx.skip();
    branch = "br5";
    const h = harness(agent());
    // `keys/` is inside the project by name only: the path is checked canonical.
    expect(failure(await h.call("tx.commit", commit(add("keys/id_rsa"))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { path: outside } });
    expect(failure(await h.call("tx.commit", commit(add(join(dirA, "keys", "id_rsa"))))))?.toMatchObject({ code: "PATH_NOT_ALLOWED" });
    expect(h.seen).toEqual([]);
  });

  // Pending until 7G Task 9 (`asset.update`, model v8) is on integration: then `asset.update`
  // joins `PATH_OPS` (`chain/resolve.ts`, one line) and this test runs.
  test.skip("agent_commit_asset_update_outside_roots_refused (pending 7G Task 9: asset.update not on integration)", async () => {
    branch = "br5";
    const h = harness(agent());
    expect(failure(await h.call("tx.commit", commit(update(outside))))).toMatchObject({ code: "PATH_NOT_ALLOWED", details: { tag: "tx.commit", path: outside } });
    expect(failure(await h.call("tx.commit", commit(update("clip.mp4"))))).toBeUndefined();
  });
});
