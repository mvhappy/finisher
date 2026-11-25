// Per-author reviews of a shared branch through a real server (arch D42, #307; control-plane spec
// §8.1, §8.2; sub-project 7 §5.4): a parent and its co-writer each get the review item of their
// own author for their root, derived from the session the chain authenticated, never from the
// payload; a sole session's item is the whole branch, a person's commit on it included; a
// request for a try is author-less; a session's end is `branchReady` only for its own open
// records; a person's merge of one writer's item leaves the branch while the other is live, and
// the last writer's end archives a root a review merged all of (#352).
// Sessions on the scripted `fake` harness (a test-hooks build run with `FIN_TEST_HOOKS=1`).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ReviewItem, Session } from "@finisher/contracts";
import type { WireReviewView } from "./support/review-wire.ts";
import type { BranchView, MergeReport, ReviewPlan } from "@finisher/core-types";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { credentialPath, openSession, type SessionBranchOps } from "../src/agent/credentials.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { sessionAuthor } from "../src/agent/reach.ts";
import type { BranchReady } from "../src/agent/review-link.ts";
import { LOCAL } from "../src/principal.ts";
import { SESSION_AUTHOR } from "../src/reviews/plan.ts";
import { rpcBranchOps } from "./support/agent-open.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, commitAtHead, confirmed, type Exit, insert, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

/** The asset `boot` added, as minted (ids carry the device tag). */
let asset = "";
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
  /** The sessions whose end reached the review link. */
  readonly ended: Set<string>;
}

/** A server and a project with an asset on `main`; `ready` hears every `branchReady`. */
async function boot(): Promise<Booted> {
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING] });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  const ready: BranchReady[] = [];
  server.core.reviewLink.onBranchReady((ev) => void ready.push(ev));
  const ended = new Set<string>();
  const link = server.core.reviewLink;
  const sessionEnded = link.sessionEnded.bind(link);
  link.sessionEnded = (s) => {
    ended.add(s.id);
    sessionEnded(s);
  };
  return { local, projectId, ready, ended };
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
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await by.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more }));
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
  ok(await commitAtHead(c, projectId, { ...tx(txId, 1, [insert(at, 1, asset)]), branch: on }));
  return txId;
}

/** `c`'s review request of `source`, once the link has run. */
async function request(c: NdjsonClient, projectId: string, source: string, more: object = {}): Promise<{ review: ReviewItem; existing: boolean }> {
  const r = ok<{ review: ReviewItem; existing: boolean }>(await c.call("review.request", { projectId, source, title: "Ready", ...more }));
  await server.core.reviewLink.settled();
  return r;
}

const viewOf = async (local: NdjsonClient, itemId: string) => ok<WireReviewView & { plan: ReviewPlan }>(await local.call("review.get", { itemId }));
const statuses = (plan: ReviewPlan) => Object.fromEntries(plan.entries.filter((e) => e.branch === plan.sourceHead.branch).map((e) => [e.txId, e.status]));
const branchOf = async (c: NdjsonClient, projectId: string, branch: string) => ok<{ branches: BranchView[] }>(await c.call("branch.list", { projectId, all: true })).branches.find((x) => x.id === branch)!;

describe("per-author items of a shared root", () => {
  test("the parent and its co-writer each get the item of their own author, keyed by the session", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    const p1 = await edit(parent.client, b.projectId, root);
    const c1 = await edit(co.client, b.projectId, root, 2);
    const mine = await request(parent.client, b.projectId, root);
    const theirs = await request(co.client, b.projectId, root);
    expect(mine.review.author).toBe(sessionAuthor(parent.session));
    expect(theirs.review.author).toBe(sessionAuthor(co.session));
    expect(mine.review.id).not.toBe(theirs.review.id);
    // The author is the shape the records carry.
    for (const s of [parent.session, co.session]) expect(SESSION_AUTHOR.test(sessionAuthor(s))).toBe(true);
    const listed = await viewOf(b.local, mine.review.id);
    expect(listed.plan.entries.find((e) => e.txId === p1)?.author).toBe(mine.review.author);
    expect(statuses(listed.plan)).toEqual({ [p1]: "willMerge", [c1]: "excluded" });
    expect(statuses((await viewOf(b.local, theirs.review.id)).plan)).toEqual({ [p1]: "excluded", [c1]: "willMerge" });
    // Asked again, each answers its own; a person's request is the whole branch.
    expect((await request(co.client, b.projectId, root)).review.id).toBe(theirs.review.id);
    expect((await request(parent.client, b.projectId, root)).review.id).toBe(mine.review.id);
    const whole = await request(b.local, b.projectId, root);
    expect(whole.review.author).toBeUndefined();
    expect(statuses((await viewOf(b.local, whole.review.id)).plan)).toEqual({ [p1]: "willMerge", [c1]: "willMerge" });
    // Each request was linked to its own session.
    expect(b.ready.filter((e) => e.reviewId === mine.review.id).map((e) => e.sessionId)).toEqual([parent.session.id, parent.session.id]);
    expect(b.ready.filter((e) => e.reviewId === theirs.review.id).map((e) => e.sessionId)).toEqual([co.session.id, co.session.id]);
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
    expect(ok<{ review: ReviewItem }>(asParent).review.author).toBe(sessionAuthor(parent.session));
    expect(ok<{ review: ReviewItem }>(asPerson).review.author).toBeUndefined();
    const items = ok<{ reviews: ReviewItem[] }>(await b.local.call("review.list", { projectId: b.projectId, kind: "branchReview" })).reviews;
    expect(items.some((i) => i.author === sessionAuthor(co.session))).toBe(false);
  });

  test("a sole session's item is the whole branch, a person's commit on it included; a try's is author-less", async () => {
    const b = await boot();
    const solo = await start(b.local, b.projectId);
    const root = solo.session.rootBranch!;
    const s1 = await edit(solo.client, b.projectId, root);
    const p1 = id();
    ok(await commit(b.local, b.projectId, { ...tx(p1, 1, [insert(3, 1, asset)]), branch: root, author: "ann" }));
    const { review: item } = await request(solo.client, b.projectId, root);
    expect(item.author).toBe(sessionAuthor(solo.session));
    expect(statuses((await viewOf(b.local, item.id)).plan)).toEqual({ [s1]: "willMerge", [p1]: "willMerge" });
    // A try of its own: not its root, so the whole try.
    const made = ok<{ branchInfo: BranchView }>(await solo.client.call("branch.create", { projectId: b.projectId, txId: id(), author: "x", name: "try-1", from: root }));
    await edit(solo.client, b.projectId, made.branchInfo.id, 4);
    const onTry = await request(solo.client, b.projectId, made.branchInfo.id);
    expect(onTry.review.author).toBeUndefined();
    expect(onTry.review.source).toBe(made.branchInfo.id);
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
    const { review: item } = await request(parent.client, b.projectId, root);
    const r = ok<{ review: ReviewItem; archived: boolean }>(await b.local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));
    expect(r.review.state).toBe("merged");
    expect(r.archived).toBe(false);
    expect((await branchOf(b.local, b.projectId, root)).state).not.toBe("archived");
    // Not a person's branch (which is never archived): only the live co-writer keeps it.
    expect((await branchOf(b.local, b.projectId, root)).author).toMatch(/^(agent|mcp):/);
  });
});

describe("a co-writer's records hidden from the plan (#307 review)", () => {
  test("a target forked after the co-writer's record, the co-writer ended: the parent's item is strict, its merge leaves a person's edit, and the root stays while the parent is live", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(co.client, b.projectId, root);
    // A person's fork of the root after the co-writer's record: that record is common history.
    const fork = ok<{ branchInfo: BranchView }>(await b.local.call("branch.create", { projectId: b.projectId, txId: id(), author: "ann", name: "fork", from: root })).branchInfo;
    ok(await b.local.call("agent.session.end", { sessionId: co.session.id }));
    await server.core.reviewLink.settled();
    const a1 = await edit(parent.client, b.projectId, root, 2);
    const p1 = id();
    ok(await commit(b.local, b.projectId, { ...tx(p1, 1, [insert(4, 1, asset)]), branch: root, author: "ann" }));
    const { review: item } = await request(parent.client, b.projectId, root, { into: fork.id });
    expect(item).toMatchObject({ author: sessionAuthor(parent.session), target: fork.id });
    expect(statuses((await viewOf(b.local, item.id)).plan)).toEqual({ [a1]: "willMerge", [p1]: "excluded" });
    const merged = ok<{ review: ReviewItem; merge: MergeReport; archived: boolean }>(await b.local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));
    expect(merged.merge.merged).toEqual([a1]);
    expect(merged.archived).toBe(false);
    // The person's edit reaches the fork through the whole branch's item; the parent is live, so the root stays.
    const whole = await request(b.local, b.projectId, root, { into: fork.id });
    expect(whole.review.author).toBeUndefined();
    const last = ok<{ merge: MergeReport; archived: boolean }>(await b.local.call("review.merge", { itemId: whole.review.id, expect: whole.review.snapshot, idemKey: id(), acceptPending: true }));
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

describe("archive at the last writer's end (#352)", () => {
  const SYSTEM = "system:finisherd";
  /** `clip.delete` of the clip the test inserted on main, as minted. */
  let DEL_C1: Record<string, unknown> = {};
  const code = (e: Exit) => (e.ok ? undefined : e.error.code);

  /** A person's merge of `item` with its pending records. */
  const reviewMerge = async (b: Booted, item: ReviewItem) =>
    ok<{ review: ReviewItem; merge: MergeReport; archived: boolean }>(await b.local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));

  /** Waits until each of `ids` has ended and its end's checks (the review link's) are done. */
  async function endsChecked(b: Booted, ...ids: string[]): Promise<void> {
    await until(() => ids.every((s) => b.ended.has(s)), `the ends of ${ids.join(", ")}`);
    await server.core.reviewLink.settled();
  }

  /** The `branchSet` records of `root` (on its parent's log, `main`). */
  async function archives(b: Booted, root: string) {
    type LogRecord = { tx: { txId: string; author: string }; link?: { kind: string; branchId?: string; archived?: boolean } };
    const log = ok<{ records: LogRecord[] }>(await b.local.call("history.log", { projectId: b.projectId, branch: "main", limit: 100 }));
    return log.records.filter((r) => r.link?.kind === "branchSet" && r.link.branchId === root).map((r) => ({ txId: r.tx.txId, author: r.tx.author, archived: r.link!.archived }));
  }

  const conflicts = async (b: Booted, root: string) =>
    ok<{ reviews: ReviewItem[] }>(await b.local.call("review.list", { projectId: b.projectId, kind: "mergeConflict" })).reviews.filter((i) => i.source === root);
  const stateOf = async (b: Booted, root: string) => (await branchOf(b.local, b.projectId, root)).state;
  const end = async (b: Booted, s: Session) => ok(await b.local.call("agent.session.end", { sessionId: s.id }));
  const remove = async (s: Session) => ok(await confirmed(await server.console(), "agent.session.delete", { sessionId: s.id }));

  /** A shared root whose records (the parent's, then the co-writer's) were merged into main while both were live. */
  async function mergedWhileLive(b: Booted) {
    const w = await writers(b);
    await edit(w.parent.client, b.projectId, w.root);
    await edit(w.co.client, b.projectId, w.root, 2);
    expect((await reviewMerge(b, (await request(w.parent.client, b.projectId, w.root)).review)).archived).toBe(false);
    expect((await reviewMerge(b, (await request(b.local, b.projectId, w.root)).review)).archived).toBe(false);
    return w;
  }

  /** What the review link warns on stderr while `f` runs. */
  async function warnings(f: () => Promise<void>): Promise<string[]> {
    const seen: string[] = [];
    const spy = vi.spyOn(process.stderr, "write").mockImplementation((chunk: unknown) => (seen.push(String(chunk)), true));
    try {
      await f();
    } finally {
      spy.mockRestore();
    }
    return seen.filter((s) => s.includes("at its end"));
  }

  test("a shared root merged while a writer was live is archived at the last writer's end, by the system, its conflict items superseded", async () => {
    const b = await boot();
    DEL_C1 = { op: "clip.delete", clip: minted(await commit(b.local, b.projectId, tx(id(), 1, [insert(0, 5, asset)])), "$c") };
    const { parent, co, root } = await writers(b);
    const p1 = await edit(parent.client, b.projectId, root, 10);
    const c1 = id();
    ok(await commit(co.client, b.projectId, { ...tx(c1, (await branchOf(b.local, b.projectId, root)).head, [DEL_C1]), branch: root }));
    // Another branch deletes the same clip: merging the root into it conflicts.
    const other = ok<{ branchInfo: BranchView }>(await b.local.call("branch.create", { projectId: b.projectId, txId: id(), author: "ann", name: "other", from: "main" })).branchInfo;
    ok(await commit(b.local, b.projectId, { ...tx(id(), other.head, [DEL_C1]), branch: other.id }));
    expect(code(await b.local.call("history.merge", { projectId: b.projectId, txId: id(), author: "ann", from: root, into: other.id }))).toBe("CONFLICT");
    expect(await conflicts(b, root)).toMatchObject([{ state: "open", target: other.id }]);
    // The parent's item merges with the co-writer live: the root stays (#307).
    const first = await reviewMerge(b, (await request(parent.client, b.projectId, root)).review);
    expect(first.merge.merged).toEqual([p1]);
    expect(first.archived).toBe(false);
    // The co-writer's record through the whole branch's item, both live: it stays.
    const whole = await request(b.local, b.projectId, root);
    expect(whole.review.author).toBeUndefined();
    const second = await reviewMerge(b, whole.review);
    expect(second.merge.merged).toEqual([c1]);
    expect(second.archived).toBe(false);
    expect(await stateOf(b, root)).not.toBe("archived");
    // The parent's end ends its co-writer (`rootEnded`); the last end archives the root.
    await end(b, parent.session);
    await endsChecked(b, parent.session.id, co.session.id);
    expect(get(co.session.id)).toMatchObject({ status: "ended", statusReason: "rootEnded" });
    expect(await stateOf(b, root)).toBe("archived");
    const records = await archives(b, root);
    expect(records).toMatchObject([{ author: SYSTEM, archived: true }]);
    expect([`${parent.session.id}.end.archive`, `${co.session.id}.end.archive`]).toContain(records[0]!.txId);
    expect(await conflicts(b, root)).toMatchObject([{ state: "superseded", closedBy: SYSTEM }]);
  });

  test("writers that asked for reviews of the root themselves: archived at the last end", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(parent.client, b.projectId, root);
    await edit(co.client, b.projectId, root, 2);
    for (const c of [parent.client, co.client]) expect((await reviewMerge(b, (await request(c, b.projectId, root)).review)).archived).toBe(false);
    // Both ends take the link's early return for branchReady (a review of the root recorded).
    for (const s of [parent.session, co.session]) expect(server.core.store.reviews.of(s.id)).toHaveLength(1);
    await end(b, parent.session);
    await endsChecked(b, parent.session.id, co.session.id);
    expect(await stateOf(b, root)).toBe("archived");
    expect(await archives(b, root)).toMatchObject([{ author: SYSTEM, archived: true }]);
  });

  test("an open author item of another writer keeps the root", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(parent.client, b.projectId, root);
    await edit(co.client, b.projectId, root, 2);
    expect((await reviewMerge(b, (await request(parent.client, b.projectId, root)).review)).archived).toBe(false);
    // The co-writer's own item stays open; the whole branch's item merges its record.
    const theirs = await request(co.client, b.projectId, root);
    expect((await reviewMerge(b, (await request(b.local, b.projectId, root)).review)).archived).toBe(false);
    await end(b, parent.session);
    await endsChecked(b, parent.session.id, co.session.id);
    expect(server.core.store.get(co.session.id)?.status).toBe("ended");
    expect(ok<WireReviewView>(await b.local.call("review.get", { itemId: theirs.review.id })).review.state).toBe("open");
    expect(await stateOf(b, root)).not.toBe("archived");
    expect(await archives(b, root)).toEqual([]);
  });

  test("a record left keeps the root: only the parent's item merged", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(parent.client, b.projectId, root);
    await edit(co.client, b.projectId, root, 2);
    expect((await reviewMerge(b, (await request(parent.client, b.projectId, root)).review)).archived).toBe(false);
    await end(b, parent.session);
    await endsChecked(b, parent.session.id, co.session.id);
    expect(await stateOf(b, root)).not.toBe("archived");
    expect(await archives(b, root)).toEqual([]);
  });

  test("a root never merged by a review is left alone", async () => {
    const b = await boot();
    const solo = await start(b.local, b.projectId);
    const root = solo.session.rootBranch!;
    await edit(solo.client, b.projectId, root);
    ok(await b.local.call("history.merge", { projectId: b.projectId, txId: id(), author: "ann", from: root, into: "main" }));
    await end(b, solo.session);
    await endsChecked(b, solo.session.id);
    expect(await stateOf(b, root)).not.toBe("archived");
    expect(await archives(b, root)).toEqual([]);
  });

  test("deleted ends: the last writer's archives the root", async () => {
    const b = await boot();
    const { parent, co, root } = await mergedWhileLive(b);
    // A deleted parent interrupts its co-writer, which is still a writer: the root stays.
    await remove(parent.session);
    await endsChecked(b, parent.session.id);
    await until(() => get(co.session.id).status === "interrupted", "the co-writer interrupted");
    expect(await stateOf(b, root)).not.toBe("archived");
    await remove(co.session);
    await endsChecked(b, co.session.id);
    expect(await stateOf(b, root)).toBe("archived");
    expect(await archives(b, root)).toEqual([{ txId: `${co.session.id}.end.archive`, author: SYSTEM, archived: true }]);
  });

  test("a deleted last writer whose own records are left does not archive the root", async () => {
    const b = await boot();
    const { parent, co, root } = await writers(b);
    await edit(parent.client, b.projectId, root);
    await edit(co.client, b.projectId, root, 2);
    expect((await reviewMerge(b, (await request(parent.client, b.projectId, root)).review)).archived).toBe(false);
    await remove(parent.session);
    await endsChecked(b, parent.session.id);
    await until(() => get(co.session.id).status === "interrupted", "the co-writer interrupted");
    await remove(co.session);
    await endsChecked(b, co.session.id);
    expect(await stateOf(b, root)).not.toBe("archived");
    expect(await archives(b, root)).toEqual([]);
  });

  test("both writers ending in one tick archive the root once, without a warning", async () => {
    const b = await boot();
    const { parent, co, root } = await mergedWhileLive(b);
    const warned = await warnings(async () => {
      await Promise.all([b.local.call("agent.session.end", { sessionId: co.session.id }), b.local.call("agent.session.end", { sessionId: parent.session.id })]);
      await endsChecked(b, parent.session.id, co.session.id);
    });
    expect(warned).toEqual([]);
    expect(await stateOf(b, root)).toBe("archived");
    expect(await archives(b, root)).toMatchObject([{ author: SYSTEM, archived: true }]);
  });

  test("a protected root is refused: the ends succeed, with a warning only", async () => {
    const b = await boot();
    const { parent, co, root } = await mergedWhileLive(b);
    ok(await confirmed(await server.console(), "review.policy", { projectId: b.projectId, protected: ["main", root] }));
    const warned = await warnings(async () => {
      await end(b, parent.session);
      await endsChecked(b, parent.session.id, co.session.id);
    });
    expect(warned.length).toBeGreaterThan(0);
    expect(warned.every((w) => w.includes("cannot archive") && w.includes("is protected"))).toBe(true);
    for (const s of [parent.session, co.session]) expect(get(s.id).status).toBe("ended");
    expect(await stateOf(b, root)).not.toBe("archived");
    expect(await archives(b, root)).toEqual([]);
  });

  test("a sole writer's root whose left record a person dropped later is archived at its end", async () => {
    const b = await boot();
    const solo = await start(b.local, b.projectId);
    const root = solo.session.rootBranch!;
    const s1 = await edit(solo.client, b.projectId, root);
    const s2 = await edit(solo.client, b.projectId, root, 2);
    const { review: item } = await request(solo.client, b.projectId, root);
    const decided = ok<WireReviewView>(await b.local.call("review.decide", { itemId: item.id, expect: item.snapshot, decisions: [{ txId: s1, decision: "accept" }] }));
    const merged = ok<{ merge: MergeReport; archived: boolean }>(await b.local.call("review.merge", { itemId: item.id, expect: decided.review.snapshot, idemKey: id() }));
    expect(merged.merge.merged).toEqual([s1]);
    expect(merged.archived).toBe(false);
    ok(await b.local.call("history.drop", { projectId: b.projectId, txId: id(), author: "ann", from: root, into: "main", drops: [s2] }));
    await end(b, solo.session);
    await endsChecked(b, solo.session.id);
    expect(await stateOf(b, root)).toBe("archived");
    expect(await archives(b, root)).toEqual([{ txId: `${solo.session.id}.end.archive`, author: SYSTEM, archived: true }]);
  });
});
