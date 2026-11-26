// A joiner's failed open runs its root's end check (#367 path 1; control-plane spec §8.2): an
// `openSession` that fails after the joiner's row was recorded ends it in the store directly, so
// no runtime `after` stage sees that end; `SessionCredentials.ended` (bound to the review link's
// `sessionEnded` with the reviews) runs the end's check, keyed `<joinerId>.end.archive`. A failed
// open of a root the session made is unchanged: no end check. Against a real server and
// `control.db`; the writers are opened and ended through the store as the runtime does, without
// a run (so no cascade ends the joiner first).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { ReviewItem, Session } from "@finisher/contracts";
import type { BranchView, CommittedTx } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { credentialPath, type OpenSession, openSession, type SessionCredentials } from "../src/agent/credentials.ts";
import { finError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { open, rpcBranchOps } from "./support/agent-open.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, commitAtHead, insert, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let server: AgentServer;
/** The asset `boot` added, as minted (ids carry the device tag). */
let asset = "";

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-archive-sweep-"));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
});

afterEach(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;
const SYSTEM = "system:finisherd";

async function boot(): Promise<{ local: NdjsonClient; projectId: string }> {
  server = new AgentServer(serverData, { timers: false });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  return { local, projectId };
}

const stateOf = async (local: NdjsonClient, projectId: string, branch: string) =>
  ok<{ branches: BranchView[] }>(await local.call("branch.list", { projectId, all: true })).branches.find((b) => b.id === branch)!.state;

/** The `branchSet` records of `root`, on its own log: `[txId, author]`. */
async function archives(local: NdjsonClient, projectId: string, root: string) {
  type LogRecord = { tx: CommittedTx["tx"]; link?: { kind: string; branchId?: string } };
  const log = ok<{ records: LogRecord[] }>(await local.call("history.log", { projectId, branch: root, limit: 100 }));
  return log.records.filter((r) => r.link?.kind === "branchSet" && r.link.branchId === root).map((r) => [r.tx.txId, r.tx.author]);
}

/** Ends `s` as the runtime's end does (the store, the outbox, the review link's check), without a cascade. */
async function endAsRuntime(s: Session): Promise<void> {
  const { session } = server.core.store.apply(s.id, { kind: "ended", reason: "briefDone" });
  server.core.credentials.drain(s.id);
  server.core.reviewLink.sessionEnded(session);
  await server.core.reviewLink.settled();
}

/** `core.credentials` with its mint replaced by `mint` (the hook a test fails the open at). */
function credsWith(mint: () => Promise<void>, ended: (s: Session) => void = (s) => server.core.credentials.ended(s)): SessionCredentials {
  const c = server.core.credentials;
  return {
    claimRoot: (...a: Parameters<SessionCredentials["claimRoot"]>) => c.claimRoot(...a),
    drain: (sessionId?: string) => c.drain(sessionId),
    ended,
    mintForSession: () => Effect.flatMap(Effect.promise(mint), () => Effect.fail(finError("INTERNAL", "the mint was refused", {}))),
  } as unknown as SessionCredentials;
}

const request = (local: NdjsonClient, projectId: string, root: string): Promise<{ item: ReviewItem }> => Promise.resolve(local.call("review.request", { projectId, source: root, title: "Ready" })).then((e) => ({ item: ok<{ review: ReviewItem }>(e).review }));

/** A session to open on a new root of its own. */
const madeReq = (projectId: string): OpenSession => ({
  projectId,
  harness: "builtin",
  provider: "openrouter",
  model: "anthropic/claude-sonnet-5.5",
  weights: "closed",
  mode: "draft",
  budget: {},
  createdBy: { principal: { kind: "local", id: "local" } },
  role: "editor",
});

/** A co-writer of `parent` on `root`. */
const joinReq = (projectId: string, parent: Session, root: string): OpenSession => ({ ...madeReq(projectId), role: "fixer", root, parent: parent.id, rootSession: parent.id, depth: 1 });

describe("a joiner's failed open (#367)", () => {
  test("the last real writer ended while the joiner was recorded: the joiner's end archives the root by its key", async () => {
    const { local, projectId } = await boot();
    const core = server.core;
    const parent = (await open(core, local, projectId)).session;
    const root = parent.rootBranch!;
    const co = (await open(core, local, projectId, { root, parent: parent.id, role: "fixer" })).session;
    // Both write the root, and a person merges all of it with both live: the merge defers the archive.
    for (const [s, at] of [[parent, 0], [co, 2]] as const) {
      const c = await server.agent(credentialPath(core.store.root, s.id));
      ok(await commitAtHead(c, projectId, { ...tx(id(), 1, [insert(at, 1, asset)]), branch: root }));
    }
    const { item } = await request(local, projectId, root);
    const merged = ok<{ archived: boolean }>(await local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));
    expect(merged.archived).toBe(false);
    await endAsRuntime(co);
    expect(await stateOf(local, projectId, root)).not.toBe("archived");
    // A joiner of the parent is recorded; the parent's end then counts it as live; its open fails.
    let atParentsEnd: string | undefined;
    const creds = credsWith(async () => {
      await endAsRuntime(parent);
      atParentsEnd = await stateOf(local, projectId, root);
    });
    const refused = await Effect.runPromise(Effect.flip(openSession({ creds, store: core.store, ops: rpcBranchOps(local), ids: core.ids }, joinReq(projectId, parent, root), LOCAL)));
    expect(refused.message).toBe("the mint was refused");
    expect(atParentsEnd).not.toBe("archived");
    await core.reviewLink.settled();
    const joiner = core.store.list({}).sessions.find((s) => s.statusReason === "INTERNAL")!;
    expect(joiner).toMatchObject({ status: "ended", rootBranch: root, parent: parent.id });
    expect(await stateOf(local, projectId, root)).toBe("archived");
    expect(await archives(local, projectId, root)).toEqual([[`${joiner.id}.end.archive`, SYSTEM]]);
  });

  test("a failed open of a root the session made, or a join refused before its record: no end check", async () => {
    const { local, projectId } = await boot();
    const core = server.core;
    const checked: string[] = [];
    const creds = credsWith(async () => undefined, (s) => void checked.push(s.id));
    expect((await Effect.runPromise(Effect.flip(openSession({ creds, store: core.store, ops: rpcBranchOps(local, core), ids: core.ids }, madeReq(projectId), LOCAL)))).message).toBe("the mint was refused");
    const ended = core.store.list({}).sessions.find((s) => s.statusReason === "INTERNAL")!;
    expect(ended.status).toBe("ended");
    // Its branch stays, as on any end.
    expect(await stateOf(local, projectId, ended.rootBranch!)).not.toBe("archived");
    // A joiner refused before any record (its parent is no writer of the root).
    const other = (await open(core, local, projectId)).session;
    expect((await Effect.runPromise(Effect.flip(openSession({ creds, store: core.store, ops: rpcBranchOps(local), ids: core.ids }, joinReq(projectId, other, ended.rootBranch!), LOCAL)))).code).toBe("SESSION_ENDED");
    await core.reviewLink.settled();
    expect(checked).toEqual([]);
  });
});

describe("a review merged while its root was archived (#367 review)", () => {
  /** A session's root with one record of it, and a person's review of it; the session ended with no check. */
  async function reviewed(local: NdjsonClient, projectId: string) {
    const core = server.core;
    const s = (await open(core, local, projectId)).session;
    const root = s.rootBranch!;
    const c = await server.agent(credentialPath(core.store.root, s.id));
    ok(await commitAtHead(c, projectId, { ...tx(id(), 1, [insert(0, 1, asset)]), branch: root }));
    const { item } = await request(local, projectId, root);
    core.store.apply(s.id, { kind: "ended", reason: "briefDone" });
    core.credentials.drain(s.id);
    return { root, item };
  }

  test("is marked: restored, it is left alone on the next load", async () => {
    const { local, projectId } = await boot();
    // A control root the load does sweep: merged with its co-writer live, both ended without a check.
    const core = server.core;
    const parent = (await open(core, local, projectId)).session;
    const control = parent.rootBranch!;
    const co = (await open(core, local, projectId, { root: control, parent: parent.id, role: "fixer" })).session;
    for (const [s, at] of [[parent, 0], [co, 2]] as const) {
      const c = await server.agent(credentialPath(core.store.root, s.id));
      ok(await commitAtHead(c, projectId, { ...tx(id(), 1, [insert(at, 1, asset)]), branch: control }));
    }
    const first = await request(local, projectId, control);
    expect(ok<{ archived: boolean }>(await local.call("review.merge", { itemId: first.item.id, expect: first.item.snapshot, idemKey: id(), acceptPending: true })).archived).toBe(false);
    for (const s of [parent, co]) (core.store.apply(s.id, { kind: "ended", reason: "briefDone" }), core.credentials.drain(s.id));
    // The root a person archives with its review open, then merges and restores (merged last: planned first).
    const { root, item } = await reviewed(local, projectId);
    ok(await local.call("branch.set", { projectId, txId: id(), author: "ann", branch: root, archived: true }));
    ok(await local.call("review.merge", { itemId: item.id, expect: item.snapshot, idemKey: id(), acceptPending: true }));
    ok(await local.call("branch.set", { projectId, txId: id(), author: "ann", branch: root, archived: false }));
    // The next load.
    ok(await local.call("project.close", { projectId }));
    for (let i = 0; i < 200 && (await stateOf(local, projectId, control)) !== "archived"; i++) await new Promise((r) => setTimeout(r, 25));
    expect(await stateOf(local, projectId, control)).toBe("archived");
    expect(await stateOf(local, projectId, root)).not.toBe("archived");
    expect((await archives(local, projectId, root)).map(([, author]) => author)).toEqual(["ann", "ann"]);
  });
});
