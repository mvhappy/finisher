// Branch writer membership (arch D42, #306; sub-project 7 §5.1, §6.3): a running parent adds a
// child as a co-writer of its own root branch (`agent.session.start {coWriter: true}`) instead
// of forking a child branch. The co-writer's `rootBranch` is the parent's root: no branch is
// made; each writes as its own author and rolls back only its own units; a forked child's
// subtree stays out of every writer's reach; `BRANCH_IN_USE` admits a live writer's child only;
// a writer leaves by ending. Against a real server and `control.db`, sessions on the scripted
// `fake` harness (a test-hooks build run with `FIN_TEST_HOOKS=1`).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ChildResult, Run, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { sessionAuthor } from "../src/agent/reach.ts";
import type { ToolCall, ToolOutcome } from "../src/agent/runtime-deps.ts";
import { controlDbPath } from "../src/control/db.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, commitAtHead, confirmed, type Exit, insert, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
/** A run that never ends by itself (the session stays `running`; a parent spawns from it). */
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };
/** One run: a tool call (the test's work for that session, `fakeTools`), then a reply; `stop` how the turn ends. */
const workTurn = (k: number, stop = "endTurn") => [
  { emit: [{ type: "toolStarted", providerId: `t${k}`, tool: "fin", input: { argv: ["edit"] } }] },
  { awaitTool: `t${k}` },
  { emit: [msg(`run ${k} done`), { type: "turnCompleted", stopReason: stop }] },
];
/** A root session's runs (`endTurn` leaves a root idle). */
const WORKER: FakeScript = { name: "worker", turns: [1, 2, 3, 4].map((k) => workTurn(k)) };
/** A child's runs: `maxTokens`, so it stays idle after each (an `endTurn` brief would end it). */
const CHILD: FakeScript = { name: "child", turns: [1, 2, 3].map((k) => workTurn(k, "maxTokens")) };

/** What each session's next tool call does; a first call with nothing queued takes `firstWork`. */
const work = new Map<string, Array<() => Promise<void>>>();
const firstWork: Array<(sessionId: string) => Promise<void>> = [];
const fakeTools = {
  run: async (c: ToolCall): Promise<ToolOutcome> => {
    const queued = work.get(c.sessionId)?.shift();
    if (queued !== undefined) await queued();
    else await firstWork.shift()?.(c.sessionId);
    return { ok: true, output: { exit: 0 } };
  },
};

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-cowriter-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  work.clear();
  firstWork.length = 0;
});

afterEach(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

/** The asset the test project got, as minted (ids carry the device tag). */
let asset = "";
/** A server whose fake opens `scripts` in order (the last repeats), and a project with an asset on `main`. */
async function boot(scripts: readonly FakeScript[], more: { afterChildOpened?: (childId: string) => Promise<void> } = {}) {
  server = new AgentServer(serverData, { timers: false, fakeScripts: scripts, fakeTools, ...more });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  return { local, projectId };
}

const get = (sessionId: string) => server.core.store.get(sessionId)!;
const runs = (sessionId: string): Run[] => server.core.store.runs(sessionId);

async function until<A>(f: () => A | undefined | false, what: string, ms = 8000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

const status = (sessionId: string, want: Session["status"]) => until(() => get(sessionId).status === want, `${sessionId} ${want}`);
const clientOf = (sessionId: string) => server.agent(credentialPath(server.core.store.root, sessionId));

/** A root session started by a person, in its first run (or idle without a prompt); its credential's client. */
async function root(local: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) {
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", JSON.parse(JSON.stringify({ projectId, harness: "fake", prompt: "go", ...more }))));
  await until(() => get(session.id).status === "running" || get(session.id).status === "idle", `${session.id} started`);
  return { session, client: await clientOf(session.id) };
}

const spawnRaw = (parent: NdjsonClient, projectId: string, role: string, more: Record<string, unknown> = {}) =>
  parent.call("agent.session.start", { projectId, role, prompt: `brief for a ${role}`, ...more });

/** A child of `parent` (`coWriter` unless `more` says otherwise): its session and credential's client. */
async function spawn(parent: NdjsonClient, projectId: string, role = "fixer", more: Record<string, unknown> = { coWriter: true }) {
  const r = ok<{ sessionInfo: Session; runInfo?: Run }>(await spawnRaw(parent, projectId, role, more));
  return { session: r.sessionInfo, client: await clientOf(r.sessionInfo.id) };
}

type Branch = { id: string; name: string; parent?: string; head: number; state?: string };
const branches = async (c: NdjsonClient, projectId: string) => ok<{ branches: Branch[] }>(await c.call("branch.list", { projectId, all: true })).branches;
const branchOf = async (c: NdjsonClient, projectId: string, branch: string) => (await branches(c, projectId)).find((b) => b.id === branch)!;

/** A commit on `branch` as `c`; its txId. */
async function edit(c: NdjsonClient, projectId: string, branch: string, at = 0): Promise<string> {
  const txId = id();
  ok(await commitAtHead(c, projectId, { ...tx(txId, 1, [insert(at, 1, asset)]), branch }));
  return txId;
}
const write = (c: NdjsonClient, projectId: string, branch: string, at = 0) => commitAtHead(c, projectId, { ...tx(id(), 1, [insert(at, 1, asset)]), branch });
const details = (e: Exit) => (e.ok ? undefined : (e.error.details as Record<string, unknown>));
const authorOf = async (c: NdjsonClient, projectId: string, txId: string) => ok<{ record: { tx: { author: string } } }>(await c.call("tx.get", { projectId, txId })).record.tx.author;

/** A branch beneath `from` made by `c` and recorded as its try; its id. */
async function tryBranch(c: NdjsonClient, projectId: string, from: string, name: string): Promise<string> {
  const made = ok<{ branchInfo: { id: string } }>(await c.call("branch.create", { projectId, txId: id(), author: "x", from, name }));
  ok(await c.call("agent.self.try", { action: "record", branch: made.branchInfo.id }));
  return made.branchInfo.id;
}

/** A person's start on an existing branch (`OpenSession.root`: no RPC carries it). */
const personOn = (local: NdjsonClient, projectId: string, branch: string) => open(server.core, local, projectId, { root: branch, harness: "fake" });

describe("joining the parent's root", () => {
  test("co_writer_joins_parent_root: no branch made; root, base and default are the parent's root; ls and the wait name it; both write it as their own authors", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const before = await branches(local, projectId);
    const c = await spawn(p.client, projectId, "fixer");
    expect(c.session).toMatchObject({ parent: p.session.id, rootSession: p.session.id, depth: 1, rootBranch: r, base: { branch: r, seq: before.find((b) => b.id === r)!.head } });
    expect(await branches(local, projectId)).toHaveLength(before.length);
    expect(server.core.store.state(c.session.id).defaultBranch).toBe(r);
    const listed = ok<{ sessions: Session[] }>(await p.client.call("agent.session.list", { projectId })).sessions;
    expect(listed.map((s) => [s.id, s.rootBranch])).toEqual([[c.session.id, r]]);
    // Both write the root, each as its own author, each recorded under its own session.
    const mine = await edit(p.client, projectId, r, 0);
    const theirs = await edit(c.client, projectId, r, 1);
    expect(await authorOf(local, projectId, mine)).toBe(sessionAuthor(p.session));
    expect(await authorOf(local, projectId, theirs)).toBe(sessionAuthor(c.session));
    expect(server.core.store.txsOfSession(p.session.id).map((t) => t.txId)).toEqual([mine]);
    expect(server.core.store.txsOfSession(c.session.id).map((t) => t.txId)).toEqual([theirs]);
    // A wait answers the root as the child's branch.
    ok(await p.client.call("agent.session.end", { sessionId: c.session.id }));
    // On the wire a child's id is `session` (#571).
    const { children } = ok<{ children: Array<Omit<ChildResult, "child"> & { session: string }> }>(await p.client.call("agent.session.wait", { ids: [c.session.id], timeoutMs: 2000 }));
    expect(children).toEqual([expect.objectContaining({ session: c.session.id, status: "ended", branch: r })]);
    // The parent still writes its root once the co-writer ended.
    await edit(p.client, projectId, r, 2);
  });

  test("a parent on a try: the co-writer's root, base and default are the parent's root, never the try", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const t = await tryBranch(p.client, projectId, r, "try-1");
    ok(await p.client.call("agent.self.try", { action: "setDefault", branch: t }));
    await edit(p.client, projectId, t);
    const c = await spawn(p.client, projectId, "fixer");
    expect(c.session.rootBranch).toBe(r);
    expect(c.session.base).toEqual({ branch: r, seq: (await branchOf(local, projectId, r)).head });
    expect(server.core.store.state(c.session.id).defaultBranch).toBe(r);
    // The try is the parent's and the co-writer's alike: one subtree.
    await edit(c.client, projectId, t, 1);
  });

  test("a forked sibling's subtree is refused to both writers; coWriter false is a fork", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const f = await spawn(p.client, projectId, "mixer", { coWriter: false });
    expect(f.session.rootBranch).not.toBe(r);
    expect((await branchOf(local, projectId, f.session.rootBranch!)).parent).toBe(r);
    const c = await spawn(p.client, projectId, "fixer");
    for (const w of [p.client, c.client]) expect(code(await write(w, projectId, f.session.rootBranch!))).toBe("BRANCH_NOT_ALLOWED");
    expect(code(await write(c.client, projectId, "main"))).toBe("BRANCH_NOT_ALLOWED");
    ok(await write(f.client, projectId, f.session.rootBranch!));
  });

  test("a co-writer's fork is named <root name>.<role>-<n> and its subtree is subtracted for every writer", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const c = await spawn(p.client, projectId, "clip-finder");
    const g = await spawn(c.client, projectId, "clip-finder", { coWriter: false });
    const made = await branchOf(local, projectId, g.session.rootBranch!);
    expect(made).toMatchObject({ name: `${(await branchOf(local, projectId, r)).name}.clip-finder-1`, parent: r });
    expect(g.session).toMatchObject({ parent: c.session.id, rootSession: p.session.id, depth: 2 });
    for (const w of [p.client, c.client]) expect(code(await write(w, projectId, made.id))).toBe("BRANCH_NOT_ALLOWED");
    ok(await write(g.client, projectId, made.id));
  });

  test("a co-writer adds a co-writer: one root for the whole chain; the depth limit still applies", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const d1 = await spawn(p.client, projectId, "clip-finder");
    const d2 = await spawn(d1.client, projectId, "clip-finder");
    const d3 = await spawn(d2.client, projectId, "clip-finder");
    expect([d1, d2, d3].map((d) => [d.session.rootBranch, d.session.depth, d.session.rootSession])).toEqual([1, 2, 3].map((k) => [r, k, p.session.id]));
    const deep = await spawnRaw(d3.client, projectId, "clip-finder", { coWriter: true });
    expect(code(deep)).toBe("DEPTH_EXCEEDED");
    expect(details(deep)).toMatchObject({ kind: "depth", depth: 4, max: 3 });
    for (const d of [d1, d2, d3]) ok(await write(d.client, projectId, r));
  });
});

describe("refusals", () => {
  test("plan mode: an explicit plan and a role whose default is plan are INVALID_REQUEST {field: coWriter, reason: planMode}; nothing is made", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const before = await branches(local, projectId);
    for (const [role, more] of [
      ["fixer", { coWriter: true, mode: "plan" }],
      ["critic", { coWriter: true }],
    ] as const) {
      const e = await spawnRaw(p.client, projectId, role, more);
      expect(code(e), role).toBe("INVALID_REQUEST");
      expect(details(e), role).toMatchObject({ field: "coWriter", reason: "planMode" });
    }
    // With a base: the existing refusal (a child starts from its parent's branch).
    const based = await spawnRaw(p.client, projectId, "fixer", { coWriter: true, base: "main" });
    expect(details(based)).toMatchObject({ field: "base", reason: "subagent" });
    expect(server.core.store.tree.children(p.session.id)).toEqual([]);
    expect(await branches(local, projectId)).toHaveLength(before.length);
  });

  test("a person's coWriter is INVALID_REQUEST {field: coWriter, reason: noParent}; coWriter false starts as ever", async () => {
    const { local, projectId } = await boot([WORKING]);
    const before = server.core.store.list({ projectId, limit: 200 }).sessions.length;
    const e = await local.call("agent.session.start", { projectId, harness: "fake", coWriter: true });
    expect(code(e)).toBe("INVALID_REQUEST");
    expect(details(e)).toMatchObject({ field: "coWriter", reason: "noParent" });
    expect(server.core.store.list({ projectId, limit: 200 }).sessions).toHaveLength(before);
    ok(await local.call("agent.session.start", { projectId, harness: "fake", coWriter: false }));
  });

  test("branch_in_use: a person's start on the shared root, or a session whose parent writes another branch, names the lowest-id writer", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const c = await spawn(p.client, projectId, "fixer");
    const lowest = [p.session.id, c.session.id].sort()[0];
    await expect(personOn(local, projectId, r)).rejects.toMatchObject({ code: "BRANCH_IN_USE", details: { branch: r, sessionId: lowest } });
    const other = await root(local, projectId);
    await expect(open(server.core, local, projectId, { root: r, parent: other.session.id, harness: "fake" })).rejects.toMatchObject({ code: "BRANCH_IN_USE", details: { branch: r, sessionId: lowest } });
  });

  test("a co-writer's failed record (its carve re-checked) leaves the shared root as it was", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId, { budget: { tokens: 10_000 } });
    const r = p.session.rootBranch!;
    const before = await branches(local, projectId);
    const db = new DatabaseSync(controlDbPath(serverData));
    db.exec("CREATE TRIGGER no_carve BEFORE INSERT ON budget_carves BEGIN SELECT RAISE(ABORT, 'refused'); END");
    try {
      expect((await spawnRaw(p.client, projectId, "fixer", { coWriter: true, budget: { tokens: 1000 } })).ok).toBe(false);
    } finally {
      db.exec("DROP TRIGGER no_carve");
      db.close();
    }
    expect(await branches(local, projectId)).toEqual(before);
    expect((await branchOf(local, projectId, r)).state).not.toBe("archived");
    expect(server.core.store.tree.children(p.session.id)).toEqual([]);
    ok(await write(p.client, projectId, r));
  });
});

describe("leaving by ending", () => {
  test("a root parent's end ends its co-writer and frees the root", async () => {
    const { local, projectId } = await boot([WORKING]);
    const p = await root(local, projectId);
    const r = p.session.rootBranch!;
    const c = await spawn(p.client, projectId, "fixer");
    ok(await local.call("agent.session.end", { sessionId: p.session.id }));
    await status(c.session.id, "ended");
    expect(get(c.session.id).statusReason).toBe("rootEnded");
    const again = await personOn(local, projectId, r);
    expect(again.session.rootBranch).toBe(r);
  });

  test("a mid-level parent's end interrupts its co-writer, which still holds the root against a third start; its end frees it", async () => {
    const { local, projectId } = await boot([WORKING]);
    const top = await root(local, projectId);
    const m = await spawn(top.client, projectId, "clip-finder", { coWriter: false });
    const mr = m.session.rootBranch!;
    const c = await spawn(m.client, projectId, "clip-finder");
    expect(c.session.rootBranch).toBe(mr);
    ok(await top.client.call("agent.session.end", { sessionId: m.session.id }));
    await status(c.session.id, "interrupted");
    expect(get(c.session.id).statusReason).toBe("parentEnded");
    await expect(personOn(local, projectId, mr)).rejects.toMatchObject({ code: "BRANCH_IN_USE", details: { branch: mr, sessionId: c.session.id } });
    // The top session cannot write it either: a live session's root.
    expect(code(await write(top.client, projectId, mr))).toBe("BRANCH_NOT_ALLOWED");
    ok(await local.call("agent.session.end", { sessionId: c.session.id }));
    const again = await personOn(local, projectId, mr);
    expect(again.session.rootBranch).toBe(mr);
  });

  for (const stop of ["end", "delete"] as const) {
    test(`a co-writer spawn racing its mid-level parent's ${stop} fails and leaves no writer holding the root (#306 re-review)`, async () => {
    let opened!: (id: string) => void;
    let release!: () => void;
    const paused = new Promise<string>((r) => (opened = r));
    const gate = new Promise<void>((r) => (release = r));
    let pause = false;
    const { local, projectId } = await boot([WORKING], {
      afterChildOpened: async (childId) => {
        if (!pause) return;
        opened(childId);
        await gate;
      },
    });
    const top = await root(local, projectId);
    const m = await spawn(top.client, projectId, "clip-finder", { coWriter: false });
    const mr = m.session.rootBranch!;
    pause = true;
    const spawning = spawnRaw(m.client, projectId, "clip-finder", { coWriter: true });
    const childId = await paused;
    expect(get(childId)).toMatchObject({ parent: m.session.id, rootBranch: mr });
    // The mid-level parent, the root's only other writer, ends (or a person deletes it) before the spawn goes on.
    if (stop === "end") ok(await top.client.call("agent.session.end", { sessionId: m.session.id }));
    else ok(await confirmed(await server.console(), "agent.session.delete", { sessionId: m.session.id }));
    release();
    expect((await spawning).ok).toBe(false);
    // The child is ended, not left interrupted holding the root; its brief never ran.
    await status(childId, "ended");
    expect(runs(childId)).toEqual([]);
    expect(server.core.store.tree.liveRoots(projectId).filter((r) => r.rootBranch === mr)).toEqual([]);
    const again = await personOn(local, projectId, mr);
    expect(again.session.rootBranch).toBe(mr);
    });
  }
});

describe("rollback per author", () => {
  /** `sessionId` is idle after `count` runs. */
  const settled = (sessionId: string, count: number) =>
    until(() => runs(sessionId).length === count && runs(sessionId).at(-1)!.status !== "running" && get(sessionId).status === "idle", `${sessionId}: ${count} runs, idle`);
  /** Run `count + 1` of `sessionId`, whose tool call does `f`; prompted by `by`. */
  async function runWith(by: NdjsonClient, sessionId: string, f: () => Promise<void>) {
    const count = runs(sessionId).length;
    work.set(sessionId, [...(work.get(sessionId) ?? []), f]);
    ok(await by.call("agent.session.prompt", { sessionId, text: `run ${count + 1}` }));
    await settled(sessionId, count + 1);
  }
  type Rolled = { undone: string[] };

  test("each writer's rollback undoes only its own units; the parent's with a live co-writer is SESSION_BUSY {liveChildren}", async () => {
    const { local, projectId } = await boot([WORKER, CHILD]);
    const { sessionInfo: ps } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "fake" }));
    await status(ps.id, "idle");
    const p = await clientOf(ps.id);
    const r = ps.rootBranch!;
    const t: Record<string, string> = {};
    await runWith(local, ps.id, async () => void (t.a1 = await edit(p, projectId, r, 0)));
    // Run 2 spawns the co-writer, whose brief (its run 1) commits c1 on the shared root once a2
    // landed: each edit commits at the head it read, so two at once would refuse one (#993).
    let cs = "";
    let a2Landed!: () => void;
    const a2 = new Promise<void>((resolve) => (a2Landed = resolve));
    firstWork.push(async (sid) => {
      await a2;
      t.c1 = await edit(await clientOf(sid), projectId, r, 10);
    });
    await runWith(local, ps.id, async () => {
      try {
        cs = ok<{ sessionInfo: Session }>(await p.call("agent.session.start", { projectId, role: "fixer", prompt: "brief", coWriter: true })).sessionInfo.id;
        t.a2 = await edit(p, projectId, r, 20);
      } finally {
        a2Landed();
      }
    });
    await settled(cs, 1);
    const c = await clientOf(cs);
    await runWith(local, cs, async () => void (t.c2 = await edit(c, projectId, r, 30)));
    expect(server.core.store.txsOfSession(ps.id).map((x) => x.txId)).toEqual([t.a1, t.a2]);
    expect(server.core.store.txsOfSession(cs).map((x) => x.txId)).toEqual([t.c1, t.c2]);
    // The parent: busy while its co-writer lives.
    const busy = await local.call("agent.session.rollback", { sessionId: ps.id, toRun: 1 });
    expect(code(busy)).toBe("SESSION_BUSY");
    expect(details(busy)).toMatchObject({ reason: "liveChildren", children: [cs] });
    // The co-writer back to its run 1: its c2 only.
    expect(ok<Rolled>(await local.call("agent.session.rollback", { sessionId: cs, toRun: 1 })).undone).toEqual([t.c2]);
    // It ends; the parent back to its run 1: its a2 only, the co-writer's c1 stands.
    ok(await local.call("agent.session.end", { sessionId: cs }));
    expect(ok<Rolled>(await local.call("agent.session.rollback", { sessionId: ps.id, toRun: 1 })).undone).toEqual([t.a2]);
    const outcome = (txId: string) => server.core.store.outcomes.of(txId).map((o) => o.verdict);
    expect([t.a1!, t.a2!, t.c1!, t.c2!].map(outcome)).toEqual([[], ["undone"], [], ["undone"]]);
  });
});
