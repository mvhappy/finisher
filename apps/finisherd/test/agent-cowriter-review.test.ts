// Per-author reviews of a shared branch through a real server (arch D42, #307; control-plane spec
// §8.1, §8.2; sub-project 7 §5.4): a parent and its co-writer each get the review item of their
// own author for their root, derived from the session the chain authenticated, never from the
// payload; a sole session's item is the whole branch, a person's commit on it included; a
// request for a try is author-less; a session's end is `branchReady` only for its own open
// records; a person's merge of one writer's item leaves the branch while the other is live.
// Sessions on the scripted `fake` harness (a test-hooks build run with `FIN_TEST_HOOKS=1`).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ReviewItem, ReviewView, Session } from "@finisher/contracts";
import type { BranchView, MergeReport, ReviewPlan } from "@finisher/core-types";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { credentialPath, openSession, type SessionBranchOps } from "../src/agent/credentials.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { sessionAuthor } from "../src/agent/reach.ts";
import type { BranchReady } from "../src/agent/review-link.ts";
import { LOCAL } from "../src/principal.ts";
import { SESSION_AUTHOR } from "../src/reviews/plan.ts";
import { rpcBranchOps } from "./support/agent-open.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, insert, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
/** A run that never ends by itself (the session stays `running`; a parent spawns from it). */
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-cowriter-review-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

interface Booted {
  readonly local: NdjsonClient;
  readonly projectId: string;
  readonly ready: BranchReady[];
}

/** A server and a project with an asset on `main`; `ready` hears every `branchReady`. */
async function boot(): Promise<Booted> {
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING] });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  const ready: BranchReady[] = [];
  server.core.reviewLink.onBranchReady((ev) => void ready.push(ev));
  return { local, projectId, ready };
}

const get = (sessionId: string) => server.core.store.get(sessionId)!;

async function until<A>(f: () => A | undefined | false, what: string, ms = 8000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

/** A session `by` started (a person: `local`; a parent: its own client); its credential's client. */
async function start(by: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) {
  const { session } = ok<{ session: Session }>(await by.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more }));
  await until(() => get(session.id).status === "running", `${session.id} running`);
  return { session, client: await server.agent(credentialPath(server.core.store.root, session.id)) };
}

/** A root session and its co-writer, both on the root. */
async function writers(b: Booted) {
  const parent = await start(b.local, b.projectId);
  const co = await start(parent.client, b.projectId, { role: "fixer", coWriter: true });
  expect(co.session.rootBranch).toBe(parent.session.rootBranch);
  return { parent, co, root: parent.session.rootBranch! };
}

/** A commit on `on` as `c`; its txId. */
async function edit(c: NdjsonClient, projectId: string, on: string, at = 0): Promise<string> {
  const txId = id();
  ok(await commit(c, projectId, { ...tx(txId, 1, [insert(at)]), branch: on }));
  return txId;
}

/** `c`'s review request of `source`, once the link has run. */
async function request(c: NdjsonClient, projectId: string, source: string, more: object = {}): Promise<{ item: ReviewItem; existing: boolean }> {
  const r = ok<{ item: ReviewItem; existing: boolean }>(await c.call("review.request", { projectId, source, title: "Ready", ...more }));
  await server.core.reviewLink.settled();
  return r;
}

const viewOf = async (local: NdjsonClient, itemId: string) => ok<ReviewView & { plan: ReviewPlan }>(await local.call("review.get", { itemId }));
const statuses = (plan: ReviewPlan) => Object.fromEntries(plan.entries.filter((e) => e.branch === plan.source.branch).map((e) => [e.txId, e.status]));
const branchOf = async (c: NdjsonClient, projectId: string, branch: string) => ok<{ branches: BranchView[] }>(await c.call("branch.list", { projectId, all: true })).branches.find((x) => x.id === branch)!;

describe("per-author items of a shared root", () => {
  test("the parent and its co-writer each get the item of their own author, keyed by the session", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    const p1 = await edit(parent.client, b.projectId, root);
    const c1 = await edit(co.client, b.projectId, root, 2);
    const mine = await request(parent.client, b.projectId, root);
    const theirs = await request(co.client, b.projectId, root);
    expect(mine.item.author).toBe(sessionAuthor(parent.session));
    expect(theirs.item.author).toBe(sessionAuthor(co.session));
    expect(mine.item.id).not.toBe(theirs.item.id);
    // The author is the shape the records carry.
    for (const s of [parent.session, co.session]) expect(SESSION_AUTHOR.test(sessionAuthor(s))).toBe(true);
    const listed = await viewOf(b.local, mine.item.id);
    expect(listed.plan.entries.find((e) => e.txId === p1)?.author).toBe(mine.item.author);
    expect(statuses(listed.plan)).toEqual({ [p1]: "willMerge", [c1]: "excluded" });
    expect(statuses((await viewOf(b.local, theirs.item.id)).plan)).toEqual({ [p1]: "excluded", [c1]: "willMerge" });
    // Asked again, each answers its own; a person's request is the whole branch.
    expect((await request(co.client, b.projectId, root)).item.id).toBe(theirs.item.id);
    expect((await request(parent.client, b.projectId, root)).item.id).toBe(mine.item.id);
    const whole = await request(b.local, b.projectId, root);
    expect(whole.item.author).toBeUndefined();
    expect(statuses((await viewOf(b.local, whole.item.id)).plan)).toEqual({ [p1]: "willMerge", [c1]: "willMerge" });
    // Each request was linked to its own session.
    expect(b.ready.filter((e) => e.reviewId === mine.item.id).map((e) => e.sessionId)).toEqual([parent.session.id, parent.session.id]);
    expect(b.ready.filter((e) => e.reviewId === theirs.item.id).map((e) => e.sessionId)).toEqual([co.session.id, co.session.id]);
  });

  test("a payload's author is ignored: never the item's", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(parent.client, b.projectId, root);
    await edit(co.client, b.projectId, root, 2);
    const forged = { author: sessionAuthor(co.session) };
    const asParent = await parent.client.call("review.request", { projectId: b.projectId, source: root, title: "Ready", ...forged });
    const asPerson = await b.local.call("review.request", { projectId: b.projectId, source: root, title: "Ready", ...forged });
    await server.core.reviewLink.settled();
    // The schema drops the field: the parent gets its own item, the person the whole branch's.
    expect(ok<{ item: ReviewItem }>(asParent).item.author).toBe(sessionAuthor(parent.session));
    expect(ok<{ item: ReviewItem }>(asPerson).item.author).toBeUndefined();
    const items = ok<{ items: ReviewItem[] }>(await b.local.call("review.list", { projectId: b.projectId, kind: "branchReview" })).items;
    expect(items.some((i) => i.author === sessionAuthor(co.session))).toBe(false);
  });

  test("a sole session's item is the whole branch, a person's commit on it included; a try's is author-less", async () => {
    const b = await boot();
    const solo = await start(b.local, b.projectId);
    const root = solo.session.rootBranch!;
    const s1 = await edit(solo.client, b.projectId, root);
    const p1 = id();
    ok(await commit(b.local, b.projectId, { ...tx(p1, 1, [insert(3)]), branch: root, author: "ann" }));
    const { item } = await request(solo.client, b.projectId, root);
    expect(item.author).toBe(sessionAuthor(solo.session));
    expect(statuses((await viewOf(b.local, item.id)).plan)).toEqual({ [s1]: "willMerge", [p1]: "willMerge" });
    // A try of its own: not its root, so the whole try.
    const made = ok<{ branch: BranchView }>(await solo.client.call("branch.create", { projectId: b.projectId, txId: id(), author: "x", name: "try-1", from: root }));
    await edit(solo.client, b.projectId, made.branch.id, 4);
    const onTry = await request(solo.client, b.projectId, made.branch.id);
    expect(onTry.item.author).toBeUndefined();
    expect(onTry.item.source).toBe(made.branch.id);
  });
});

describe("a writer's end and its own records (review link, #307)", () => {
  test("branchReady at an end only for the session's own open records, both ways", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    const c1 = await edit(co.client, b.projectId, root);
    await edit(parent.client, b.projectId, root, 2);
    // The co-writer's record reaches main; the parent's is still open.
    const merged = ok<MergeReport>(await b.local.call("history.merge", { projectId: b.projectId, txId: id(), author: "ann", from: root, into: "main", include: [c1] }));
    expect(merged.merged).toEqual([c1]);
    ok(await b.local.call("agent.session.end", { sessionId: co.session.id }));
    await server.core.reviewLink.settled();
    expect(b.ready.filter((e) => e.sessionId === co.session.id)).toEqual([]);
    // The parent's own record is open: its end is ready.
    ok(await b.local.call("agent.session.end", { sessionId: parent.session.id }));
    await server.core.reviewLink.settled();
    expect(b.ready.filter((e) => e.sessionId === parent.session.id)).toMatchObject([{ branch: root, projectId: b.projectId }]);
    expect(b.ready.every((e) => e.reviewId === undefined)).toBe(true);
  });
});

describe("archive with a writer live (arch D42)", () => {
  test("a person's merge of the parent's item with the co-writer live keeps the branch", async () => {
    const b = await boot();
    const { parent, root } = await writers(b);
    await edit(parent.client, b.projectId, root);
    const { item } = await request(parent.client, b.projectId, root);
    const r = ok<{ item: ReviewItem; archived: boolean }>(await b.local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));
    expect(r.item.state).toBe("merged");
    expect(r.archived).toBe(false);
    expect((await branchOf(b.local, b.projectId, root)).state).not.toBe("archived");
    // Not a person's branch (which is never archived): only the live co-writer keeps it.
    expect((await branchOf(b.local, b.projectId, root)).createdBy).toMatch(/^(agent|mcp):/);
  });
});

describe("a co-writer's records hidden from the plan (#307 review)", () => {
  test("a target forked after the co-writer's record, the co-writer ended: the parent's item is strict, its merge leaves a person's edit, and the root stays while the parent is live", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(co.client, b.projectId, root);
    // A person's fork of the root after the co-writer's record: that record is common history.
    const fork = ok<{ branch: BranchView }>(await b.local.call("branch.create", { projectId: b.projectId, txId: id(), author: "ann", name: "fork", from: root })).branch;
    ok(await b.local.call("agent.session.end", { sessionId: co.session.id }));
    await server.core.reviewLink.settled();
    const a1 = await edit(parent.client, b.projectId, root, 2);
    const p1 = id();
    ok(await commit(b.local, b.projectId, { ...tx(p1, 1, [insert(4)]), branch: root, author: "ann" }));
    const { item } = await request(parent.client, b.projectId, root, { into: fork.id });
    expect(item).toMatchObject({ author: sessionAuthor(parent.session), target: fork.id });
    expect(statuses((await viewOf(b.local, item.id)).plan)).toEqual({ [a1]: "willMerge", [p1]: "excluded" });
    const merged = ok<{ item: ReviewItem; merge: MergeReport; archived: boolean }>(await b.local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));
    expect(merged.merge.merged).toEqual([a1]);
    expect(merged.archived).toBe(false);
    // The person's edit reaches the fork through the whole branch's item; the parent is live, so the root stays.
    const whole = await request(b.local, b.projectId, root, { into: fork.id });
    expect(whole.item.author).toBeUndefined();
    const last = ok<{ merge: MergeReport; archived: boolean }>(await b.local.call("review.merge", { itemId: whole.item.id, expect: whole.item.snapshot, idemKey: id(), acceptPending: true }));
    expect(last.merge.merged).toEqual([p1]);
    expect(last.archived).toBe(false);
    expect((await branchOf(b.local, b.projectId, root)).state).not.toBe("archived");
  });
});

describe("a co-writer's join of an archived root (#307 review)", () => {
  const joinReq = (projectId: string, parent: Session, root: string) => ({
    projectId,
    harness: "fake" as const,
    provider: "local" as const,
    model: "fake",
    weights: "unknown" as const,
    mode: "draft" as const,
    budget: {},
    createdBy: { principal: { kind: "local" as const, id: "local" } },
    role: "fixer",
    root,
    parent: parent.id,
    rootSession: parent.id,
    depth: 1,
  });

  test("a root archived after the join's first look is refused at its second, and the joiner ends", async () => {
    const b = await boot();
    const parent = await start(b.local, b.projectId);
    const root = parent.session.rootBranch!;
    const base = rpcBranchOps(b.local);
    let looks = 0;
    // The archive lands between the join's first look and its record.
    const archive = Effect.promise(() => b.local.call("branch.set", { projectId: b.projectId, txId: id(), author: "ann", branch: root, archived: true }));
    const ops: SessionBranchOps = { ...base, branches: (p) => Effect.tap(base.branches(p), () => (looks++ === 0 ? Effect.asVoid(archive) : Effect.void)) };
    const core = server.core;
    const refused = await Effect.runPromise(Effect.flip(openSession({ creds: core.credentials, store: core.store, ops, ids: core.ids }, joinReq(b.projectId, parent.session, root), LOCAL)));
    expect(refused).toMatchObject({ code: "BRANCH_ARCHIVED", details: { branch: root } });
    const joiners = core.store.list({}).sessions.filter((s) => s.parent === parent.session.id);
    expect(joiners).toHaveLength(1);
    expect(joiners[0]!.status).toBe("ended");
  });

  test("a root archived before the join is refused before any record", async () => {
    const b = await boot();
    const parent = await start(b.local, b.projectId);
    const root = parent.session.rootBranch!;
    ok(await b.local.call("branch.set", { projectId: b.projectId, txId: id(), author: "ann", branch: root, archived: true }));
    const core = server.core;
    const refused = await Effect.runPromise(Effect.flip(openSession({ creds: core.credentials, store: core.store, ops: rpcBranchOps(b.local), ids: core.ids }, joinReq(b.projectId, parent.session, root), LOCAL)));
    expect(refused).toMatchObject({ code: "BRANCH_ARCHIVED", details: { branch: root } });
    expect(core.store.list({}).sessions.filter((s) => s.parent === parent.session.id)).toEqual([]);
  });
});
