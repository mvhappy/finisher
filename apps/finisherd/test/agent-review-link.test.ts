// Review requests from sessions and critics on child branches (sub-project 7B Task 11, plan
// Decisions 25 and 26; spec §5.4, §6.2, §9.1, §12.5). Against a real server and `control.db`,
// sessions on the scripted `fake` harness (a test-hooks build run with `FIN_TEST_HOOKS=1`): a
// `draft` session's `review.request` opens a 5E item for its branch, is recorded on the session
// and emits `branchReady`; a session ending with unmerged commits and no review emits it once;
// a critic on a reviewed branch works on a child branch of it; the outcome tracker emits 5E's
// `review.verdict` v1 and counts a review's merge once; the runtime's archive of a branch tells
// 5E's conflict items.
import { execFile } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { FinRpcs, type FinRpcTag, type Principal, type ReviewItem, type Session } from "@finisher/contracts";
import type { WireReviewView } from "./support/review-wire.ts";
import type { BranchView } from "@finisher/core-types";
import { kindVersion } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { credentialPath, MODE_SCOPES, NEVER_SESSION_SCOPES, openSession, registryBranchOps } from "../src/agent/credentials.ts";
import { BranchReach } from "../src/agent/reach.ts";
import { LOCAL } from "../src/principal.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { type BranchReady, ReviewLink, type ReviewPort, withReviewLink } from "../src/agent/review-link.ts";
import type { AgentStore } from "../src/agent/store.ts";
import { settingsPath } from "../src/config.ts";
import { controlDbPath } from "../src/control/db.ts";
import { childEnv } from "../src/env.ts";
import { finError, toFinError } from "../src/errors.ts";
import { entries } from "./support/agent-journal.ts";
import { AgentServer, code, rpcBranchOps } from "./support/agent-server.ts";
import { addAsset, commit, commitAtHead, confirmed, type Exit, insert, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { debugBin } from "./support/debug-bin.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const FIN = debugBin("fin");
/** CI (`FIN_REQUIRE_SERVER=1`, as `fin`'s own server tests): a missing `fin` fails instead of skipping. */
const REQUIRE_FIN = process.env.FIN_REQUIRE_SERVER === "1";

let tmp: string;
let serverData: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
/** A run that never ends by itself (the session stays `running`). */
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-review-link-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

/** The asset the setup added, as minted (ids carry the device tag). */
let asset = "";

/** A server (diagnostics on: the journal records `review.verdict`) and a project with an asset on `main`. */
async function boot() {
  writeFileSync(settingsPath(serverData), JSON.stringify({ privacy: { diagnostics: "on" } }));
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING] });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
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

/** A session a person started in its first run; its credential's client. */
async function start(local: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) {
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "fake", prompt: "go", ...more }));
  await until(() => get(session.id).status === "running", `${session.id} running`);
  return { session, client: await server.agent(credentialPath(server.core.store.root, session.id)) };
}

const branches = async (c: NdjsonClient, projectId: string) => ok<{ branches: BranchView[] }>(await c.call("branch.list", { projectId, all: true })).branches;
const branch = async (c: NdjsonClient, projectId: string, idOf: string) => (await branches(c, projectId)).find((b) => b.id === idOf)!;

/** A commit on `on` as `c`; its txId. */
async function edit(c: NdjsonClient, projectId: string, on: string, at = 0): Promise<string> {
  const txId = id();
  ok(await commitAtHead(c, projectId, { ...tx(txId, 1, [insert(at, 1, asset)]), branch: on }));
  return txId;
}

/** The chain's branch reach over `c`'s branch list (what `handlers.ts` builds over the registry). */
function reachOf(c: NdjsonClient): BranchReach {
  const projects = {
    branches: (p: string) => Effect.promise(async () => await branches(c, p)),
    resolveBranch: (p: string, ref: string) => Effect.promise(async () => (await branches(c, p)).find((b) => b.id === ref || b.name === ref)!.id),
  } as unknown as ChainProjects;
  return new BranchReach(server.core.store, server.core.lineage, projects);
}

const request = (c: NdjsonClient, projectId: string, source: string) => c.call("review.request", { projectId, source, title: "Ready" });
const outcomes = (txId: string) => server.core.store.outcomes.of(txId).map((o) => ({ verdict: o.verdict, via: o.via, by: o.by, emitted: o.emitted }));

/** The `review.verdict` entries journalled so far (`diagnostics.status` flushes the journal). */
async function verdicts(local: NdjsonClient): Promise<Array<Record<string, any>>> { // eslint-disable-line @typescript-eslint/no-explicit-any
  ok(await local.call("diagnostics.status", {}));
  return entries(serverData, "events").filter((e) => e.kind === "review.verdict").map((e) => e.payload);
}

describe("review.write in the session modes", () => {
  test("draft and auto hold review.write; no mode holds review.decide or branch.protected", () => {
    expect(MODE_SCOPES.draft).toContain("review.write");
    expect(MODE_SCOPES.auto).toContain("review.write");
    expect(MODE_SCOPES.plan).not.toContain("review.write");
    for (const [mode, scopes] of Object.entries(MODE_SCOPES)) {
      expect(scopes, mode).not.toContain("review.decide");
      expect(scopes, mode).not.toContain("branch.protected");
    }
    expect(NEVER_SESSION_SCOPES.has("review.decide")).toBe(true);
    expect(NEVER_SESSION_SCOPES.has("branch.protected")).toBe(true);
  });
});

describe("a session's review request", () => {
  test("from a draft session: a 5E item for its branch, recorded on the session, branchReady with the head seq, a notice in its run", async () => {
    const { local, projectId, ready } = await boot();
    const { session: s, client: a } = await start(local, projectId, { mode: "draft" });
    const root = s.rootBranch!;
    await edit(a, projectId, root);
    const { review: item, existing } = ok<{ review: ReviewItem; existing: boolean }>(await request(a, projectId, root));
    expect(existing).toBe(false);
    expect(item).toMatchObject({ kind: "branchReview", state: "open", source: root, target: "main", requestedBy: { principalId: `agent:${s.id}` } });
    await server.core.reviewLink.settled();
    const head = (await branch(local, projectId, root)).head;
    expect(ready).toEqual([{ sessionId: s.id, projectId, branch: root, headSeq: head, reviewId: item.id }]);
    expect(server.core.store.reviews.of(s.id)).toEqual([item.id]);
    // The run goes on (Decision 25 as built): a `notice` names the item.
    const notice = await until(() => server.core.store.nodes(s.id).find((x) => x.kind === "notice" && (x.payload as { review?: unknown }).review !== undefined), "the review notice");
    expect(notice.payload).toEqual({ review: { itemId: item.id, branch: root, headSeq: head } });
    expect(get(s.id).status).toBe("running");
    // Its own item: comment, refresh and read; deciding stays a person's.
    ok(await a.call("review.comment", { itemId: item.id, body: "look at the cut" }));
    ok(await a.call("review.refresh", { itemId: item.id }));
    expect(ok<WireReviewView>(await a.call("review.get", { itemId: item.id })).review.id).toBe(item.id);
    expect(code(await a.call("review.decide", { itemId: item.id, expect: item.snapshot, decisions: [] }))).toBe("SCOPE_DENIED");
    // Asking again answers the open item, is recorded once, and is ready again.
    await edit(a, projectId, root, 1);
    expect(ok<{ review: ReviewItem; existing: boolean }>(await request(a, projectId, root))).toMatchObject({ existing: true, review: { id: item.id } });
    await server.core.reviewLink.settled();
    expect(server.core.store.reviews.of(s.id)).toEqual([item.id]);
    expect(ready.map((r) => r.headSeq)).toEqual([head, (await branch(local, projectId, root)).head]);
    // Its end emits no second branchReady: it has a review.
    ok(await local.call("agent.session.end", { sessionId: s.id }));
    await server.core.reviewLink.settled();
    expect(ready).toHaveLength(2);
  });

  test("a plan session holds no review.write; a session's review.request and review.refresh stay within its reach, comment and get do not", async () => {
    const { local, projectId, ready } = await boot();
    const planned = await start(local, projectId, { mode: "plan" });
    expect(code(await request(planned.client, projectId, "main"))).toBe("SCOPE_DENIED");
    const other = ok<{ branchInfo: BranchView }>(await local.call("branch.create", { projectId, txId: id(), author: "ann", name: "feature", from: "main" })).branchInfo.id;
    await edit(local, projectId, other);
    const { client: a, session: s } = await start(local, projectId, { mode: "draft" });
    // A person's branch is outside the session's reach (Task 11 review, S1).
    expect(code(await request(a, projectId, other))).toBe("BRANCH_NOT_ALLOWED");
    expect(code(await request(a, projectId, "feature"))).toBe("BRANCH_NOT_ALLOWED");
    const { review: item } = ok<{ review: ReviewItem }>(await request(local, projectId, other));
    expect(code(await a.call("review.refresh", { itemId: item.id }))).toBe("BRANCH_NOT_ALLOWED");
    ok(await a.call("review.comment", { itemId: item.id, body: "seen" }));
    expect(ok<WireReviewView>(await a.call("review.get", { itemId: item.id })).review.id).toBe(item.id);
    await server.core.reviewLink.settled();
    expect(ready).toEqual([]);
    expect(server.core.store.reviews.of(s.id)).toEqual([]);
  });

  test("a live critic's branch under the session's root, and a live child's root, are outside its review reach (review B1)", async () => {
    const { local, projectId, ready } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    await edit(a, projectId, root);
    ok(await request(a, projectId, root));
    const critic = await start(local, projectId, { role: "critic", mode: "draft", base: root });
    const fix = critic.session.rootBranch!;
    await edit(critic.client, projectId, fix, 3);
    expect(code(await commit(a, projectId, { ...tx(id(), 1, [insert(4, 1, asset)]), branch: fix }))).toBe("BRANCH_NOT_ALLOWED");
    expect(code(await request(a, projectId, fix))).toBe("BRANCH_NOT_ALLOWED");
    // A parent and its live child's root.
    const child = ok<{ sessionInfo: Session }>(await a.call("agent.session.start", { projectId, role: "fixer", prompt: "brief" })).sessionInfo;
    const childClient = await server.agent(credentialPath(server.core.store.root, child.id));
    await edit(childClient, projectId, child.rootBranch!, 5);
    expect(code(await request(a, projectId, child.rootBranch!))).toBe("BRANCH_NOT_ALLOWED");
    await server.core.reviewLink.settled();
    expect(ready.map((r) => r.branch)).toEqual([root]);
    // The link checks the same reach itself (the after stage, called directly).
    const after = withReviewLink({}, server.core.reviewLink, reachOf(local)).after!;
    const principal: Principal = { kind: "agent", id: s.id, scopes: [...MODE_SCOPES.draft], projects: [projectId], branches: [root], human: false };
    for (const source of [fix, child.rootBranch!]) {
      await Effect.runPromise(after("review.request", principal, { projectId }, { item: { id: `item-${source}`, kind: "branchReview", projectId, source } }, undefined));
    }
    await server.core.reviewLink.settled();
    expect(ready.map((r) => r.branch)).toEqual([root]);
    expect(server.core.store.reviews.of(s.id)).toHaveLength(1);
  });
});

describe("branchReady listeners", () => {
  // `fin` in its own process: a listener blocking this process (the server's) cannot hold a reply
  // already written. The listener holds the whole event loop until `fin` has exited: had the
  // reply waited for it, `fin` could not exit and the listener would see no exit (#505).
  test.skipIf((!existsSync(FIN) && !REQUIRE_FIN) || process.platform === "win32")("run after the reply: a slow listener does not delay `fin review request` (review S2)", async () => {
    if (!existsSync(FIN)) throw new Error(`FIN_REQUIRE_SERVER=1 but ${FIN} is missing: run \`cargo build -p fin\``);
    const { local, projectId, ready } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    await edit(a, projectId, s.rootBranch!);
    const projectDir = join(tmp, "P");
    const workspace = join(projectDir, "workspace", s.id);
    mkdirSync(workspace, { recursive: true });
    const exited = join(tmp, "fin-exited");
    let heard: string | undefined;
    server.core.reviewLink.onBranchReady(() => {
      // Only a guard against a hang: a reply held behind this listener never lets `fin` exit.
      const guard = Date.now() + 20_000;
      const nap = new Int32Array(new SharedArrayBuffer(4));
      while (!existsSync(exited) && Date.now() < guard) Atomics.wait(nap, 0, 0, 10);
      heard = existsSync(exited) ? readFileSync(exited, "utf8").trim() : undefined;
    });
    const env = { ...childEnv({ FIN_SERVER: server.info.socket, FIN_SESSION: s.id, FIN_PROJECT_DIR: projectDir }), FIN_CREDENTIAL: credentialPath(server.core.store.root, s.id) };
    await new Promise<void>((resolve) =>
      execFile("sh", ["-c", '"$0" review request --title Ready; echo "$?" > "$1.tmp"; mv "$1.tmp" "$1"', FIN, exited], { cwd: workspace, env, encoding: "utf8" }, () => resolve()),
    );
    await server.core.reviewLink.settled();
    // The listener ran, and `fin` had its reply and exited 0 while the listener held the server.
    expect(heard).toBe("0");
    expect(ready).toHaveLength(1);
  });

  test("a listener that throws, fails or rejects is isolated; an unsubscribed one is not called (review S3)", async () => {
    const warned: string[] = [];
    const { local, projectId, ready } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    await edit(a, projectId, s.rootBranch!);
    const stderr = process.stderr.write.bind(process.stderr);
    process.stderr.write = ((chunk: string | Uint8Array, ...rest: unknown[]) => {
      if (String(chunk).includes("branchReady listener")) warned.push(String(chunk));
      return (stderr as (c: string | Uint8Array, ...r: unknown[]) => boolean)(chunk, ...rest);
    }) as typeof process.stderr.write;
    let gone = 0;
    try {
      const link = server.core.reviewLink;
      link.onBranchReady(() => {
        throw new Error("sync throw");
      });
      link.onBranchReady(() => Effect.fail("effect failure"));
      link.onBranchReady(() => Promise.reject(new Error("rejected")));
      const off = link.onBranchReady(() => void gone++);
      off();
      const after: BranchReady[] = [];
      link.onBranchReady((ev) => void after.push(ev));
      ok(await request(a, projectId, s.rootBranch!));
      await link.settled();
      expect(ready).toHaveLength(1);
      expect(after).toHaveLength(1);
      expect(gone).toBe(0);
      expect(warned).toHaveLength(3);
    } finally {
      process.stderr.write = stderr;
    }
  });
});

describe("a session's end", () => {
  test("with unmerged commits and no review: branchReady once, without a review id", async () => {
    const { local, projectId, ready } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    await edit(a, projectId, root);
    await edit(a, projectId, root, 1);
    const head = (await branch(local, projectId, root)).head;
    ok(await local.call("agent.session.end", { sessionId: s.id }));
    await server.core.reviewLink.settled();
    expect(ready).toEqual([{ sessionId: s.id, projectId, branch: root, headSeq: head }]);
    // Ended is final: a second end is refused and emits nothing.
    expect(code(await local.call("agent.session.end", { sessionId: s.id }))).toBe("SESSION_ENDED");
    await server.core.reviewLink.settled();
    expect(ready).toHaveLength(1);
  });

  test("a review of another branch (a try) does not suppress the root's end event (review N3)", async () => {
    const { local, projectId, ready } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    const tryBranch = ok<{ branchInfo: { id: string } }>(await a.call("branch.create", { projectId, txId: id(), author: "x", from: root, name: "try-1" })).branchInfo.id;
    await edit(a, projectId, tryBranch);
    ok(await request(a, projectId, tryBranch));
    await edit(a, projectId, root, 1);
    ok(await local.call("agent.session.end", { sessionId: s.id }));
    await server.core.reviewLink.settled();
    expect(ready.map((r) => [r.branch, r.reviewId === undefined])).toEqual([
      [tryBranch, false],
      [root, true],
    ]);
  });

  test("without commits, with its commits merged already, or deleted: none", async () => {
    const { local, projectId, ready } = await boot();
    const idle = await start(local, projectId);
    ok(await local.call("agent.session.end", { sessionId: idle.session.id }));
    const merged = await start(local, projectId);
    await edit(merged.client, projectId, merged.session.rootBranch!);
    ok(await local.call("history.merge", { projectId, txId: id(), author: "ann", from: merged.session.rootBranch!, into: "main" }));
    ok(await local.call("agent.session.end", { sessionId: merged.session.id }));
    const deleted = await start(local, projectId);
    await edit(deleted.client, projectId, deleted.session.rootBranch!);
    ok(await confirmed(await server.console(), "agent.session.delete", { sessionId: deleted.session.id }));
    await server.core.reviewLink.settled();
    expect(ready).toEqual([]);
  });
});

describe("critics on child branches", () => {
  test("a critic on a reviewed branch works on <reviewed>.critic-<n>: it cannot write the reviewed branch, and its base seq is the head it started from", async () => {
    const { local, projectId } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    await edit(a, projectId, root);
    ok(await request(a, projectId, root));
    const reviewed = await branch(local, projectId, root);
    const critic = await start(local, projectId, { role: "critic", mode: "draft", base: root });
    const made = await branch(local, projectId, critic.session.rootBranch!);
    expect(made).toMatchObject({ name: `${reviewed.name}.critic-1`, parent: root });
    expect(critic.session.base).toMatchObject({ branch: root, seq: reviewed.head });
    expect(critic.session.base.hash).toMatch(/^blake3:/);
    expect(get(critic.session.id).base.seq).toBe(reviewed.head);
    const refused = await commit(critic.client, projectId, { ...tx(id(), 1, [insert(3, 1, asset)]), branch: root });
    expect(code(refused)).toBe("BRANCH_NOT_ALLOWED");
    await edit(critic.client, projectId, made.id, 3);
    // While the critic lives, its branch is out of the reviewed session's reach.
    expect(code(await commit(a, projectId, { ...tx(id(), 1, [insert(4, 1, asset)]), branch: made.id }))).toBe("BRANCH_NOT_ALLOWED");
  });

  test("a critic cannot take a branch under review itself as its root (review N2)", async () => {
    const { local, projectId } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    await edit(a, projectId, root);
    ok(await request(a, projectId, root));
    ok(await local.call("agent.session.end", { sessionId: s.id }));
    const core = server.core;
    const ops = { ...rpcBranchOps(local), underReview: (p: string, b: string) => core.reviewLink.underReview(p, b) };
    const req = { projectId, harness: "fake" as const, provider: "local" as const, model: "fake", weights: "unknown" as const, mode: "draft" as const, budget: {}, createdBy: { principal: { kind: "local" as const, id: "local" } }, root };
    // The critic's branch rule follows its role's `critic: true` (8J Task 5), as the planner records it.
    const critic = BUNDLED_ROLES.get("critic")!;
    const roleRecord = { id: critic.id, sha256: critic.sha256, critic: true };
    const refused = await Effect.runPromise(Effect.flip(openSession({ creds: core.credentials, store: core.store, ops, ids: core.ids }, { ...req, role: "critic", roleRecord }, LOCAL)));
    expect(refused).toMatchObject({ code: "INVALID_REQUEST", details: { field: "root", reason: "underReview" } });
    // Another role may still work on it.
    const fixer = await Effect.runPromise(openSession({ creds: core.credentials, store: core.store, ops, ids: core.ids }, { ...req, role: "fixer" }, LOCAL));
    expect(fixer.session.rootBranch).toBe(root);
  });

  test("a critic whose base is under no review gets an ordinary root", async () => {
    const { local, projectId } = await boot();
    const critic = await start(local, projectId, { role: "critic", mode: "draft", base: "main" });
    const made = await branch(local, projectId, critic.session.rootBranch!);
    expect(made.name).toBe("agent.critic-1");
  });

  test("a critic's revert of an agent transaction on its child branch is by: critic, via: critic, emitted as review.verdict v1", async () => {
    const { local, projectId } = await boot();
    expect(kindVersion("review.verdict", "agent")).toBe(1);
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    const tryBranch = ok<{ branchInfo: { id: string } }>(await a.call("branch.create", { projectId, txId: id(), author: "x", from: root, name: "try-1" })).branchInfo.id;
    const edited = await edit(a, projectId, tryBranch);
    const g = ok<{ mergeId: string }>(await a.call("history.merge", { projectId, txId: id(), author: "x", from: tryBranch, into: root }));
    ok(await request(a, projectId, root));
    const critic = await start(local, projectId, { role: "critic", mode: "draft", base: root });
    ok(await critic.client.call("history.revert", { projectId, txId: id(), author: "x", mergeId: g.mergeId, branch: critic.session.rootBranch! }));
    expect(outcomes(edited)).toEqual([{ verdict: "reverted", via: "critic", by: "critic", emitted: true }]);
    const seen = (await verdicts(local)).filter((p) => p.itemKind === "none" && p.txIds?.includes(edited));
    expect(seen).toHaveLength(1);
    expect(seen[0]).toMatchObject({ verdict: "reverted", by: "critic", via: "critic", sessionId: s.id });
  });
});

describe("a review's merge in the outcome tracker", () => {
  test("is counted once: 5E's verdict, the ledger's merged (not emitted), and no abandoned at the delete", async () => {
    const { local, projectId } = await boot();
    const { session: s, client: a } = await start(local, projectId);
    const root = s.rootBranch!;
    const t1 = await edit(a, projectId, root);
    const { review: item } = ok<{ review: ReviewItem }>(await request(a, projectId, root));
    const decided = ok<WireReviewView>(await local.call("review.decide", { itemId: item.id, expect: item.snapshot, decisions: [{ txId: t1, decision: "accept" }] }));
    ok(await local.call("review.merge", { itemId: item.id, expect: decided.review.snapshot, idemKey: "m1" }));
    expect(outcomes(t1)).toEqual([{ verdict: "merged", via: "merge", by: "user", emitted: false }]);
    ok(await confirmed(await server.console(), "agent.session.delete", { sessionId: s.id }));
    expect(outcomes(t1)).toEqual([{ verdict: "merged", via: "merge", by: "user", emitted: false }]);
    const merged = (await verdicts(local)).filter((p) => p.verdict === "merged" && p.txIds?.includes(t1));
    expect(merged).toHaveLength(1);
    expect(merged[0]).toMatchObject({ itemKind: "branchReview", by: "user" });
    expect((await verdicts(local)).filter((p) => p.txIds?.includes(t1) && p.verdict === "abandoned")).toEqual([]);
  });
});

describe("branchReady is reachable only from review.request and a session's end", () => {
  test("the chain's after stage links review.request and no other RPC", async () => {
    const { local, projectId, ready } = await boot();
    const { session: s } = await start(local, projectId);
    const after = withReviewLink({}, server.core.reviewLink, reachOf(local)).after!;
    const principal: Principal = { kind: "agent", id: s.id, scopes: [...MODE_SCOPES.draft], projects: [projectId], branches: [s.rootBranch!], human: false };
    const result = { item: { id: "item-1", kind: "branchReview", projectId, source: s.rootBranch! }, existing: false };
    const tags = [...FinRpcs.requests.keys()] as FinRpcTag[];
    expect(tags.length).toBeGreaterThan(50);
    for (const tag of tags) {
      if (tag === "review.request") continue;
      await Effect.runPromise(after(tag, principal, { projectId }, result, undefined));
    }
    await server.core.reviewLink.settled();
    expect(ready).toEqual([]);
    expect(server.core.store.reviews.of(s.id)).toEqual([]);
    await Effect.runPromise(after("review.request", principal, { projectId }, result, undefined));
    await server.core.reviewLink.settled();
    expect(ready.map((r) => r.reviewId)).toEqual(["item-1"]);
  });

  test("only the chain's after stage, the runtime's end and a joiner's failed open reach the link's emitters", () => {
    const src = join(import.meta.dirname, "..", "src");
    const files: string[] = [];
    const walk = (d: string) => {
      for (const f of readdirSync(d)) {
        const p = join(d, f);
        if (statSync(p).isDirectory()) walk(p);
        else if (p.endsWith(".ts")) files.push(p);
      }
    };
    walk(src);
    const sites = (re: RegExp) => files.filter((f) => re.test(readFileSync(f, "utf8"))).map((f) => relative(src, f).replaceAll("\\", "/")).sort();
    expect(sites(/\.requested\(/)).toEqual(["agent/review-link.ts"]);
    // The runtime's `after` stage, and a joiner's failed open (`SessionCredentials.ended`, #367).
    expect(sites(/\.sessionEnded\(/)).toEqual(["agent/runtime.ts", "agent/wiring.ts"]);
    // The runtime's notice and the `auto` merge trigger (7B Task 12, wired by `startAgentReviews`).
    expect(sites(/\.onBranchReady\(/)).toEqual(["agent/runtime.ts", "agent/wiring.ts"]);
    expect(sites(/withReviewLink\(/)).toEqual(["agent/review-link.ts", "handler-ctx.ts"]);
  });
});

describe("the end's two checks, each on its own (#352)", () => {
  /** A link over a store double (no review recorded, one commit) and a port whose `plan` or archive may fail. */
  function linkWith(fail: { plan?: boolean; archive?: boolean }) {
    const warned: string[] = [];
    const archives: Array<[string, string, string]> = [];
    const store = { reviews: { of: () => [] }, txsOfSession: () => [{ txId: "t1" }] } as unknown as AgentStore;
    const link = new ReviewLink({ store, warn: (m) => void warned.push(m) });
    const refused = finError("INTERNAL", "refused", {});
    const root: BranchView = { id: "br1", name: "agent.editor-1", display: "agent.editor-1", author: "agent:editor:s1", forkSeq: 1, head: 2, parent: "main", state: "active" };
    const port: ReviewPort = {
      resolveBranch: (_p, ref) => Effect.succeed(ref),
      branches: () => Effect.succeed([root]),
      underReview: () => false,
      reviewTarget: () => undefined,
      sourceOf: () => undefined,
      plan: () => (fail.plan === true ? Effect.fail(refused) : Effect.succeed({ conflicts: [], truncated: false, sourceHead: { branch: "br1", seq: 2 }, targetHead: { branch: "main", seq: 1 }, entries: [{ origin: "t1", txId: "t1", branch: "br1", seq: 2, kind: "edit", author: "agent:editor:s1", status: "willMerge" }] } as never)),
      archived: () => Effect.void,
      archiveFinished: (p, b, id) => (archives.push([p, b, id]), fail.archive === true ? Effect.fail(refused) : Effect.succeed(false)),
    };
    link.bind(port);
    const ready: BranchReady[] = [];
    link.onBranchReady((ev) => void ready.push(ev));
    const session = (statusReason: string) => ({ id: "s1", projectId: "p1", rootBranch: "br1", role: "editor", statusReason }) as unknown as Session;
    return { link, warned, archives, ready, session };
  }

  test("a branchReady plan that fails still runs the archive check; a failing archive still emits branchReady", async () => {
    const a = linkWith({ plan: true });
    a.link.sessionEnded(a.session("briefDone"));
    await a.link.settled();
    expect(a.archives).toEqual([["p1", "br1", "s1"]]);
    expect(a.ready).toEqual([]);
    expect(a.warned).toHaveLength(1);
    expect(a.warned[0]).toContain("cannot check session s1's branch at its end");
    const b = linkWith({ archive: true });
    b.link.sessionEnded(b.session("briefDone"));
    await b.link.settled();
    expect(b.ready).toMatchObject([{ sessionId: "s1", branch: "br1" }]);
    expect(b.warned).toHaveLength(1);
    expect(b.warned[0]).toContain("cannot archive session s1's root at its end");
  });

  test("a deleted end skips branchReady but runs the archive check", async () => {
    const a = linkWith({});
    a.link.sessionEnded(a.session("deleted"));
    await a.link.settled();
    expect(a.ready).toEqual([]);
    expect(a.archives).toEqual([["p1", "br1", "s1"]]);
    expect(a.warned).toEqual([]);
  });
});

describe("the runtime's archive of a branch (5E residual)", () => {
  test("supersedes the branch's mergeConflict items, as branch.set does", async () => {
    const { local, projectId } = await boot();
    const clip = minted(await commit(local, projectId, tx(id(), 1, [insert(0, 5, asset)])), "$c");
    const feature = ok<{ branchInfo: BranchView }>(await local.call("branch.create", { projectId, txId: id(), author: "ann", name: "feature", from: "main" })).branchInfo.id;
    const del = { op: "clip.delete", clip };
    ok(await commit(local, projectId, { ...tx(id(), (await branch(local, projectId, feature)).head, [del]), branch: feature }));
    ok(await commit(local, projectId, tx(id(), (await branch(local, projectId, "main")).head, [del])));
    expect(code(await local.call("history.merge", { projectId, txId: id(), author: "ann", from: feature, into: "main" }))).toBe("CONFLICT");
    const items = async () => ok<{ reviews: ReviewItem[] }>(await local.call("review.list", { projectId, kind: "mergeConflict" })).reviews;
    expect((await items()).map((i) => i.state)).toEqual(["open"]);
    // The runtime's branch ops (a branch made for a session that failed to record), over RPC.
    const call = <A>(tag: string, payload: unknown) =>
      Effect.flatMap(Effect.promise(() => local.call(tag, payload)), (e: Exit) => (e.ok ? Effect.succeed(e.value as A) : Effect.fail(toFinError(Object.assign(new Error(e.error.message), { ...e.error, finNode: true })))));
    const registry = {
      branches: (p: string) => call<{ branches: BranchView[] }>("branch.list", { projectId: p, all: true }),
      resolveBranch: (_p: string, ref: string) => Effect.succeed(ref),
      history: (_p: string, op: "branchCreate" | "branchSet", payload: unknown) => call(op === "branchSet" ? "branch.set" : "branch.create", payload),
    };
    const ops = registryBranchOps(registry, { actor: { kind: "local" } } as never, { archived: (p, b) => server.core.reviewLink.archived(p, b, "local:local") });
    await Effect.runPromise(ops.archiveBranch!(projectId, { txId: id(), author: "ann", branch: feature }));
    expect((await items()).map((i) => i.state)).toEqual(["superseded"]);
  });

  test("a start whose record fails archives the branch made for it through the review link", async () => {
    const { local, projectId } = await boot();
    const seen: string[] = [];
    const link = server.core.reviewLink;
    const archived = link.archived.bind(link);
    link.archived = (p, b, by) => {
      seen.push(b);
      return archived(p, b, by);
    };
    const db = new DatabaseSync(controlDbPath(serverData));
    db.exec("CREATE TRIGGER no_state BEFORE INSERT ON session_state BEGIN SELECT RAISE(ABORT, 'refused'); END");
    try {
      expect((await local.call("agent.session.start", { projectId, harness: "fake", prompt: "go" })).ok).toBe(false);
    } finally {
      db.exec("DROP TRIGGER no_state");
      db.close();
    }
    const made = (await branches(local, projectId)).filter((b) => b.name.startsWith("agent."));
    expect(made.map((b) => b.state)).toEqual(["archived"]);
    expect(seen).toEqual([made[0]!.id]);
  });
});
