// Read cursors end to end (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): two
// co-writer sessions on one root, against a real server and `control.db` (sessions on the
// scripted `fake` harness, a test-hooks build run with `FIN_TEST_HOOKS=1`). A reads, B trims the
// clip, A's trim planned before it is `CONFLICT` naming B (the store's judgment, Task 3), A is
// told B's record when it reads again and its re-planned retry commits (#634: switched on).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type BranchSeenResult, type Session, TX_SEEN_REV_CAPABILITY } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { sessionAuthor } from "../src/agent/reach.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, minted, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

/** A run that never ends by itself (the session stays `running`; a parent spawns from it). */
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "working" }] }] }, { awaitAnswer: "never" }]] };

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-seen-"));
  mkdirSync(join(tmp, "server-data"), { recursive: true, mode: 0o700 });
});
afterEach(async () => {
  await server?.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01S${String(++n).padStart(23, "0")}`;

async function until<A>(f: () => A | undefined | false, what: string, ms = 8000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

/** A running root session started by a person, and a co-writer of its root: their sessions and clients. */
async function writers() {
  server = new AgentServer(join(tmp, "server-data"), { timers: false, fakeScripts: [WORKING], fakeTools: { run: async () => ({ ok: true, output: { exit: 0 } }) } });
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  const asset = minted(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  const get = (s: string) => server.core.store.get(s)!;
  const clientOf = (s: string) => server.agent(credentialPath(server.core.store.root, s));
  const { sessionInfo: a } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "fake", prompt: "go" }));
  await until(() => get(a.id).status === "running" || get(a.id).status === "idle", "A started");
  const ca = await clientOf(a.id);
  const { sessionInfo: b } = ok<{ sessionInfo: Session }>(await ca.call("agent.session.start", { projectId, role: "fixer", prompt: "brief", coWriter: true }));
  const cb = await clientOf(b.id);
  return { local, projectId, asset, root: a.rootBranch!, a: { session: a, client: ca }, b: { session: b, client: cb } };
}

const headOf = async (c: NdjsonClient, projectId: string, branch: string) => ok<{ rev: number }>(await c.call("snapshot.get", { projectId, branch })).rev;
const seen = async (c: NdjsonClient, projectId: string, branch: string) => {
  const upTo = await headOf(c, projectId, branch);
  // On the wire `from` is `fromRev` and `more` `moreTotal` (#571).
  return ok<Omit<BranchSeenResult, "from" | "more"> & { fromRev: number; moreTotal: number }>(await c.call("branch.seen", { projectId, branch, upTo }));
};
const trim = (clip: string, delta: string) => ({ op: "clip.trim", clip, edge: "end", delta });

describe("read cursors end to end", () => {
  test("two co-writers: A reads, B trims the clip; A's next read names B's record and its retry, re-planned at the head, commits", async () => {
    const w = await writers();
    const { projectId, root } = w;
    const cursorOf = (s: Session) => server.core.store.cursors.get(sessionAuthor(s), projectId, root);
    // A's first write on the root is blind: it commits and seeds A's cursor at its own record
    // (`seenThrough`, the own-records rule, #634).
    const base = await headOf(w.a.client, projectId, root);
    const made = ok<{ bindings: Record<string, string> }>(await commit(w.a.client, projectId, { ...tx(id(), base, [{ op: "clip.insert", id: "$c", track: "t1", at: "0", asset: w.asset, sourceIn: "0", duration: "4" }]), branch: root }));
    const clip = made.bindings.$c!;
    expect(cursorOf(w.a.session)?.rev).toBe(base + 1);
    // A reads the branch (`fin` sends `branch.seen`, then acks once it has shown the answer).
    const read = await seen(w.a.client, projectId, root);
    expect(read).toMatchObject({ kept: true, fromRev: base + 1, others: [] });
    ok(await w.a.client.call("branch.seen.ack", { projectId, branch: root, receipt: read.receipt }));
    const readAt = read.through;
    expect(cursorOf(w.a.session)?.rev).toBe(readAt);
    // B trims the clip.
    ok(await commit(w.b.client, projectId, { ...tx(id(), readAt, [trim(clip, "-1")]), branch: root }));
    // A's trim planned at `readAt` is refused: B changed the clip since A read it.
    const stale = await commit(w.a.client, projectId, { ...tx(id(), readAt, [trim(clip, "-1/2")]), branch: root });
    expect(stale.ok).toBe(false);
    const refusal = stale.ok ? undefined : (stale.error as { code: string; details: { seen?: Record<string, unknown>; conflicts?: Array<{ details?: { since?: { author?: string; rev?: number } } }> } });
    expect(refusal?.code).toBe("CONFLICT");
    expect(refusal?.details.seen).toMatchObject({ seenRev: readAt, baseRev: readAt, head: readAt + 1 });
    expect(refusal?.details.conflicts?.[0]?.details?.since).toMatchObject({ rev: readAt + 1, author: sessionAuthor(w.b.session) });
    // A refusal moves nothing.
    expect(cursorOf(w.a.session)?.rev).toBe(readAt);
    // A reads again: B's record is named, and only the ack moves A's cursor.
    const again = await seen(w.a.client, projectId, root);
    expect(again.fromRev).toBe(readAt);
    expect(again.others).toEqual([expect.objectContaining({ rev: readAt + 1, author: sessionAuthor(w.b.session), ids: expect.arrayContaining([clip]) })]);
    expect(cursorOf(w.a.session)?.rev).toBe(readAt);
    ok(await w.a.client.call("branch.seen.ack", { projectId, branch: root, receipt: again.receipt }));
    expect(cursorOf(w.a.session)?.rev).toBe(readAt + 1);
    // A's retry, re-planned at the head, commits; its own record moves its cursor (#634).
    ok(await commit(w.a.client, projectId, { ...tx(id(), readAt + 1, [trim(clip, "-1/2")]), branch: root }));
    expect(cursorOf(w.a.session)?.rev).toBe(readAt + 2);
    // B's ack of A's receipt is refused: receipts are the author's own.
    const theirs = await w.b.client.call("branch.seen.ack", { projectId, branch: root, receipt: again.receipt });
    expect(theirs.ok ? undefined : theirs.error.code).toBe("INVALID_REQUEST");
  });

  test("own commits advance the cursor and stop before a co-writer's record (#634, own-records rule)", async () => {
    const w = await writers();
    const { projectId, root } = w;
    const cursorOf = (s: Session) => server.core.store.cursors.get(sessionAuthor(s), projectId, root);
    const clipAt = (at: string) => [{ op: "clip.insert", id: "$c", track: "t1", at, asset: w.asset, sourceIn: "0", duration: "1" }];
    // A writes twice without reading: each of its commits moves its cursor to its own record.
    for (const at of ["0", "10"]) {
      const h = await headOf(w.a.client, projectId, root);
      ok(await commit(w.a.client, projectId, { ...tx(id(), h, clipAt(at)), branch: root }));
      expect(cursorOf(w.a.session)?.rev).toBe(h + 1);
    }
    const mine = cursorOf(w.a.session)!.rev;
    // B adds an asset (nothing of A's): A's next write commits, judged over B's record, and A's
    // cursor stops before it (A never read it).
    ok(await commit(w.b.client, projectId, { ...tx(id(), mine, [addAsset("$b")]), branch: root }));
    ok(await commit(w.a.client, projectId, { ...tx(id(), mine + 1, clipAt("20")), branch: root }));
    expect(cursorOf(w.a.session)?.rev).toBe(mine);
    // A read through B's record and its ack move it on, as before.
    const read = await seen(w.a.client, projectId, root);
    expect(read.others.map((o) => o.rev)).toEqual([mine + 1]);
    ok(await w.a.client.call("branch.seen.ack", { projectId, branch: root, receipt: read.receipt }));
    expect(cursorOf(w.a.session)?.rev).toBe(mine + 2);
  });

  test("a cursor read before a rewind is HISTORY_REWOUND at the store, and server.hello announces tx.seenRev", async () => {
    const w = await writers();
    const { projectId, root } = w;
    const hello = ok<{ capabilities: string[] }>(await w.local.call("server.hello", {}));
    expect(hello.capabilities).toContain(TX_SEEN_REV_CAPABILITY);
    const base = await headOf(w.a.client, projectId, root);
    // A row from another line of history (same rev number, another generation).
    server.core.store.cursors.seed(sessionAuthor(w.a.session), projectId, root, { rev: base, generation: { incarnation: "rewound", n: 0 } });
    const r = await commit(w.a.client, projectId, { ...tx(id(), base, [{ op: "clip.insert", id: "$c", track: "t1", at: "0", asset: w.asset, sourceIn: "0", duration: "4" }]), branch: root });
    expect(r.ok ? undefined : r.error).toMatchObject({ code: "HISTORY_REWOUND", details: { seenRev: base } });
  });
});
