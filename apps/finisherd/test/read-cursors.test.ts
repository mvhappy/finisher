// Read cursors (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): `branch.seen` moves
// nothing and answers what other authors committed since the kept cursor with a receipt;
// `branch.seen.ack` moves the cursor only through a delivered interval. Against a real engine
// (the summary is fin-store's `seen_summary`) and a real `control.db` (agent migration 0016).
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError, Principal } from "@finisher/contracts";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { Engine } from "@finisher/fin-node";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { cursorsFollowCredentials, forgetEndedCredentials, ReadCursors, Receipts } from "../src/agent/read-cursors.ts";
import type { CredentialChange } from "../src/auth/credentials.ts";
import { AgentStore, type NewSession } from "../src/agent/store.ts";
import { branchSeenHandlers, type SeenSummary } from "../src/branch-seen.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { toFinError } from "../src/errors.ts";

const P = "P1";
const A: Principal = { kind: "agent", id: "credA", scopes: [], projects: "*", branches: "*" } as unknown as Principal;
const B: Principal = { kind: "agent", id: "credB", scopes: [], projects: "*", branches: "*" } as unknown as Principal;
const PERSON: Principal = { kind: "local", id: "local", scopes: [], projects: "*", branches: "*" } as unknown as Principal;
const AUTHORS = new Map([
  ["credA", "agent:editor:sA"],
  ["credB", "agent:editor:sB"],
]);

let tmp: string;
let control: ControlStore;
let cursors: ReadCursors;
let engine: Engine;
let receipts: Receipts;
let n = 0;

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "read-cursors-"));
  control = openControlStore(tmp, { serverId: "sid", checkpoint: false });
  const clock = manualClock(Date.now());
  cursors = new AgentStore(control, tmp, clock, systemIds(clock)).cursors;
  engine = await Engine.create(join(tmp, "server-data"), join(tmp, "Project"), "Demo", "30");
  receipts = new Receipts();
});

afterEach(async () => {
  await engine.close().catch(() => undefined);
  await control.close();
  rmSync(tmp, { recursive: true, force: true });
});

const fromNode = <A>(p: () => Promise<string>) => Effect.tryPromise({ try: async () => JSON.parse(await p()) as A, catch: (e) => toFinError(e) });
const handlers = () =>
  branchSeenHandlers({
    guard: (_tag, self) => self,
    principalOf: (o) => (o as { p: Principal }).p,
    authorOf: (p) => AUTHORS.get(p.id),
    cursors,
    receipts,
    resolveBranch: (_projectId, b) => fromNode<string>(() => engine.resolveBranch(b)),
    summary: (_projectId, b, from, upTo, reader) => fromNode<SeenSummary>(() => engine.branchSeen(b, from, upTo, reader)),
  });

type SeenAnswer = Effect.Success<ReturnType<ReturnType<typeof handlers>["branch.seen"]>>;
const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromiseExit(e);
const ok = async <A>(e: Effect.Effect<A, FinError>): Promise<A> => {
  const x = await run(e);
  if (Exit.isFailure(x)) throw new Error(`failed: ${JSON.stringify(x.cause)}`);
  return x.value;
};
const refusal = async (e: Effect.Effect<unknown, FinError>): Promise<FinError> => {
  const x = await run(e);
  if (Exit.isSuccess(x)) throw new Error("expected a refusal");
  return (Exit.findErrorOption(x) as { value: FinError }).value;
};
const seen = (p: Principal, upTo: number, from?: number): Promise<SeenAnswer> =>
  ok(handlers()["branch.seen"]({ projectId: P, branch: "main", upTo, ...(from === undefined ? {} : { from }) }, { p }));
const ack = (p: Principal, receipt: string, branch = "main") => ok(handlers()["branch.seen.ack"]({ projectId: P, branch, receipt }, { p }));
const head = async () => (JSON.parse(await engine.snapshot("main")) as { rev: number }).rev;
const generation = async () => (JSON.parse(await engine.snapshot("main")) as { generation: { incarnation: string; n: number } }).generation;

// Schema 9 (arch D40): a project location and an `fp2` fingerprint.
const addAsset = (k: number) => ({ op: "asset.add", id: "$a", location: { root: { kind: "project" }, path: `media/a${k}.mov` }, duration: "600", video: { width: 1920, height: 1080, rate: "30" }, audio: null, fingerprint: `fp2:${"0".repeat(64)}` });
/** One record per author, in order, at the head; answers the head. */
async function commitBy(...authors: string[]): Promise<number> {
  for (const author of authors) {
    const base = await head();
    await engine.commit(JSON.stringify({ txId: `t${++n}`, author, branch: "main", baseRev: base, schemaVersion: SCHEMA_VERSION, ops: [addAsset(n)] }));
  }
  return head();
}
const cursorOf = (p: Principal) => cursors.get(AUTHORS.get(p.id)!, P, "main");
/** A's cursor at the head now (a first read, acknowledged). */
async function readAll(p: Principal = A): Promise<number> {
  const h = await head();
  const r = await seen(p, h);
  expect(await ack(p, r.receipt)).toMatchObject({ moved: true, rev: h });
  return h;
}

describe("read cursors", () => {
  test("mark_is_monotonic", async () => {
    const r1 = await readAll();
    const h = await commitBy("agent:editor:sB");
    const r = await seen(A, h);
    expect(r).toMatchObject({ kept: true, from: r1, through: h, more: 0 });
    expect(await ack(A, r.receipt)).toEqual({ moved: true, rev: h });
    // An older receipt never moves it back.
    const old = receipts.issue({ author: "agent:editor:sA", projectId: P, branch: "main", generation: await generation(), from: 0, through: r1 });
    expect(await ack(A, old)).toEqual({ moved: false, rev: h });
    expect(cursorOf(A)?.rev).toBe(h);
  });

  test("mark_answers_previous_and_others", async () => {
    const r0 = await readAll();
    const h = await commitBy("agent:editor:sB", "agent:editor:sA", "person:x");
    const r = await seen(A, h);
    expect(r.from).toBe(r0);
    expect(r.others.map((o) => [o.rev, o.author])).toEqual([
      [r0 + 1, "agent:editor:sB"],
      [r0 + 3, "person:x"],
    ]);
    expect(r.others[0]).toMatchObject({ txId: expect.any(String), idsTotal: 1 });
    expect(r.others[0]!.ids).toHaveLength(1);
  });

  test("ack_of_a_truncated_summary_moves_to_its_last_record", async () => {
    const r0 = await readAll();
    const h = await commitBy(...Array<string>(25).fill("agent:editor:sB"));
    const r = await seen(A, h);
    expect(r.others).toHaveLength(20);
    expect(r.more).toBe(5);
    expect(r.through).toBe(r0 + 20);
    expect(r.others.map((o) => o.rev)).toEqual(Array.from({ length: 20 }, (_, i) => r0 + 1 + i));
    expect(await ack(A, r.receipt)).toEqual({ moved: true, rev: r0 + 20 });
    // The next read continues from there.
    const next = await seen(A, h);
    expect(next).toMatchObject({ from: r0 + 20, through: h, more: 0 });
    expect(next.others).toHaveLength(5);
  });

  test("lost_ack_leaves_the_cursor", async () => {
    const r0 = await readAll();
    const h = await commitBy("agent:editor:sB");
    await seen(A, h);
    expect(cursorOf(A)?.rev).toBe(r0);
    expect((await seen(A, h)).from).toBe(r0);
  });

  test("two_receipts_ack_in_either_order", async () => {
    await readAll();
    for (const order of [
      [0, 1],
      [1, 0],
    ]) {
      const r0 = cursorOf(A)!.rev;
      const t1 = await commitBy("agent:editor:sB");
      const first = await seen(A, t1);
      const t2 = await commitBy("agent:editor:sB");
      const second = await seen(A, t2);
      expect([first.from, second.from]).toEqual([r0, r0]);
      const receipts_ = [first.receipt, second.receipt];
      for (const i of order) await ack(A, receipts_[i]!);
      expect(cursorOf(A)?.rev).toBe(t2);
    }
  });

  test("ack_with_a_gap_moves_nothing", async () => {
    const r0 = await readAll();
    const h = await commitBy("agent:editor:sB", "agent:editor:sB", "agent:editor:sB");
    const gap = receipts.issue({ author: "agent:editor:sA", projectId: P, branch: "main", generation: await generation(), from: r0 + 1, through: h });
    expect(await ack(A, gap)).toEqual({ moved: false, rev: r0 });
  });

  test("receipt_of_another_author_or_branch_is_refused", async () => {
    await commitBy("agent:editor:sB");
    const r = await seen(A, await head());
    expect(await refusal(handlers()["branch.seen.ack"]({ projectId: P, branch: "main", receipt: r.receipt }, { p: B }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "receipt" } });
    await engine.branchCreate(JSON.stringify({ txId: "b1", author: "x", name: "other", from: "main" }));
    expect((await refusal(handlers()["branch.seen.ack"]({ projectId: P, branch: "other", receipt: r.receipt }, { p: A }))).code).toBe("INVALID_REQUEST");
    // Not one the server issued: a forged body or MAC.
    const [body] = r.receipt.split(".");
    for (const forged of [`${body}.AAAA`, "x", `${Buffer.from("[1]").toString("base64url")}.${r.receipt.split(".")[1]}`]) {
      expect((await refusal(handlers()["branch.seen.ack"]({ projectId: P, branch: "main", receipt: forged }, { p: A }))).code).toBe("INVALID_REQUEST");
    }
    expect(cursorOf(A)).toBeUndefined();
  });

  test("receipt_of_an_old_generation_moves_nothing", async () => {
    const r0 = await readAll();
    const h = await commitBy("agent:editor:sB");
    const g = await generation();
    const old = receipts.issue({ author: "agent:editor:sA", projectId: P, branch: "main", generation: { ...g, n: g.n + 1 }, from: r0, through: h });
    expect(await ack(A, old)).toEqual({ moved: false, rev: r0 });
  });

  test("another_generation_replaces_the_row", async () => {
    await commitBy("agent:editor:sB", "agent:editor:sB");
    const g = await generation();
    // A row read before a rewind: its revs say nothing of this history.
    cursors.seed("agent:editor:sA", P, "main", { rev: 1, generation: { incarnation: "before", n: 0 } });
    const h = await head();
    const r = await seen(A, h);
    expect(r).toMatchObject({ kept: true, from: h, through: h, others: [], more: 0, generation: g });
    expect(await ack(A, r.receipt)).toEqual({ moved: true, rev: h });
    expect(cursorOf(A)).toEqual({ rev: h, generation: g });
  });

  test("unkept_principal_stores_nothing_and_uses_from", async () => {
    const h = await commitBy("agent:editor:sB", "person:me", "agent:editor:sA");
    const r = await seen(PERSON, h, h - 2);
    // Every author's records: the server does not know which is the caller's own.
    expect(r).toMatchObject({ kept: false, from: h - 2, through: h });
    expect(r.others.map((o) => o.author)).toEqual(["person:me", "agent:editor:sA"]);
    expect(await ack(PERSON, r.receipt)).toEqual({ moved: false });
    expect(control.db.prepare("SELECT COUNT(*) AS n FROM read_cursors").get()).toEqual({ n: 0 });
    // A kept principal's `from` is its cursor, never the one it sends.
    expect((await seen(A, h, 0)).from).toBe(h);
  });

  test("rev_above_head_is_refused", async () => {
    const h = await commitBy("agent:editor:sB");
    expect(await refusal(handlers()["branch.seen"]({ projectId: P, branch: "main", upTo: h + 1 }, { p: A }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "upTo", head: h } });
  });

  test("an ended session's cursors are deleted with its state", async () => {
    const clock = manualClock(Date.now());
    const store = new AgentStore(control, tmp, clock, systemIds(clock));
    const s: NewSession = { id: systemIds(clock).ulid(), projectId: P, harness: "builtin", provider: "openrouter", model: "m", weights: "closed", role: "editor", mode: "draft", rootBranch: "agent/editor-1", base: { branch: "main", seq: 0 }, budget: {}, createdBy: { principal: { kind: "local", id: "local" } } };
    await store.createSession(s);
    const g = await generation();
    store.cursors.seed(`agent:editor:${s.id}`, P, "main", { rev: 1, generation: g });
    store.cursors.seed("agent:editor:other", P, "main", { rev: 1, generation: g });
    await store.delete(s.id);
    expect(store.cursors.get(`agent:editor:${s.id}`, P, "main")).toBeUndefined();
    expect(store.cursors.get("agent:editor:other", P, "main")).toBeDefined();
  });

  test("summary_on_a_fork_lists_ancestor_records_below_the_fork", async () => {
    const r0 = await head();
    await commitBy("agent:editor:sB", "agent:editor:sB");
    await engine.branchCreate(JSON.stringify({ txId: "bf", author: "x", name: "other", from: "main" }));
    const other = JSON.parse(await engine.resolveBranch("other")) as string;
    const snap = JSON.parse(await engine.snapshot("other")) as { rev: number; generation: { incarnation: string; n: number } };
    // A's cursor on the fork, below its fork point: B's records on main are what it skipped.
    cursors.seed("agent:editor:sA", P, other, { rev: r0, generation: snap.generation });
    const r = await ok(handlers()["branch.seen"]({ projectId: P, branch: "other", upTo: snap.rev }, { p: A }));
    expect(r).toMatchObject({ kept: true, from: r0, through: snap.rev });
    expect(r.others.filter((o) => o.author === "agent:editor:sB").map((o) => o.rev)).toEqual([r0 + 1, r0 + 2]);
    expect(await ack(A, r.receipt, "other")).toEqual({ moved: true, rev: snap.rev });
  });

  test("receipt_acked_under_another_project_is_refused", async () => {
    await commitBy("agent:editor:sB");
    const r = await seen(A, await head());
    expect(await refusal(handlers()["branch.seen.ack"]({ projectId: "P2", branch: "main", receipt: r.receipt }, { p: A }))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "receipt" } });
    expect(cursorOf(A)).toBeUndefined();
  });

  test("cursors_of_an_ended_credential_are_deleted", async () => {
    // #634 item 9: an `mcp` credential's and a hand-minted `agent` one's rows (author
    // `<kind>:<id>`) go when the credential ends; a session's are its session's (above).
    const g = await generation();
    for (const author of ["mcp:m1", "agent:hand1", "mcp:m2", "agent:editor:hand1"]) cursors.seed(author, P, "main", { rev: 1, generation: g });
    const listeners = new Set<(c: CredentialChange) => void>();
    const off = forgetEndedCredentials({ onChange: (f) => (listeners.add(f), () => void listeners.delete(f)) }, cursors);
    const emit = (c: CredentialChange) => listeners.forEach((f) => f(c));
    emit({ kind: "mcp", id: "m1", change: "ended" });
    emit({ kind: "agent", id: "hand1", change: "ended" });
    emit({ kind: "mcp", id: "m2", change: "minted" });
    expect(["mcp:m1", "agent:hand1", "mcp:m2", "agent:editor:hand1"].map((a) => cursors.get(a, P, "main") !== undefined)).toEqual([false, false, true, true]);
    off();
    expect(listeners.size).toBe(0);
  });

  test("cursors_of_credentials_ended_while_down_are_purged_at_start", async () => {
    // #634 review: a credential that expired or was revoked while the server was down never
    // fires `ended`; at start every credential author (`<kind>:<id>`) with no live credential
    // loses its rows. A session's author (`agent:<role>:<session>`) is its session's to purge.
    const g = await generation();
    const authors = ["mcp:live", "mcp:gone", "agent:gone", "agent:editor:sess", "local:local"];
    for (const author of authors) cursors.seed(author, P, "main", { rev: 1, generation: g });
    const listeners = new Set<(c: CredentialChange) => void>();
    const live = new Set(["mcp:live"]);
    const off = cursorsFollowCredentials(control, { onChange: (f) => (listeners.add(f), () => void listeners.delete(f)), isLive: (p) => live.has(`${p.kind}:${p.id}`) });
    expect(authors.map((a) => cursors.get(a, P, "main") !== undefined)).toEqual([true, false, false, true, true]);
    // And it follows ends from then on.
    listeners.forEach((f) => f({ kind: "mcp", id: "live", change: "ended" }));
    expect(cursors.get("mcp:live", P, "main")).toBeUndefined();
    off();
    expect(listeners.size).toBe(0);
  });

  // The own-records rule (#634; plan Task 4 point 8): `advance` moves a row to a committed
  // write's `seenThrough` by the ack rule (the row's generation is the stamp's, and
  // `stamp.seenRev <= cursor < seenThrough`); a first write seeds it there.
  const stampOf = (seenRev: number, generation: { incarnation: string; n: number }, first = false) => ({ author: "agent:editor:sA", projectId: P, branch: "main", seenRev, seenGeneration: generation, first });

  test("concurrent_ack_wins", async () => {
    const g = await generation();
    cursors.seed("agent:editor:sA", P, "main", { rev: 10, generation: g });
    // A write stamped at 5 committed with `seenThrough` 8; an ack has moved the row to 10 since.
    expect(cursors.advance(stampOf(5, g), 8)).toEqual({ moved: false, rev: 10 });
    expect(cursorOf(A)?.rev).toBe(10);
    // Another generation's stamp moves nothing either.
    expect(cursors.advance(stampOf(10, { ...g, n: g.n + 1 }), 12).moved).toBe(false);
    expect(cursorOf(A)?.rev).toBe(10);
  });

  test("two_own_commits_in_flight_both_advance", async () => {
    const g = await generation();
    for (const order of [[6, 7], [7, 6]]) {
      cursors.seed("agent:editor:sA", P, "main", { rev: 5, generation: g });
      // Both stamped at 5; each one's `seenThrough` is its own rev (no other author between).
      for (const through of order) cursors.advance(stampOf(5, g), through);
      expect(cursorOf(A)?.rev).toBe(7);
      control.db.prepare("DELETE FROM read_cursors").run();
    }
    // A first write seeds the row at its `seenThrough`; a stamp that is not first makes no row.
    expect(cursors.advance(stampOf(5, g), 9)).toEqual({ moved: false });
    expect(cursorOf(A)).toBeUndefined();
    expect(cursors.advance(stampOf(5, g, true), 9)).toEqual({ moved: true, rev: 9 });
    expect(cursorOf(A)).toEqual({ rev: 9, generation: g });
  });

  test("lone_writer_past_1024_records_commits", { timeout: 300_000 }, async () => {
    // A writer that never reads: each committed write moves its cursor (store `seenThrough`,
    // then `advance`), so its window never grows past the cap with its own records.
    const author = "agent:editor:sA";
    let g = await generation();
    for (let i = 0; i < 1032; i++) {
      const base = await head();
      const row = cursors.get(author, P, "main");
      const stamp = row === undefined ? stampOf(base, g, true) : stampOf(row.rev, row.generation);
      const meta = JSON.stringify({ seenGeneration: stamp.seenGeneration });
      const answer = JSON.parse(await engine.commit(JSON.stringify({ txId: `own${i}`, author, branch: "main", baseRev: base, schemaVersion: SCHEMA_VERSION, seenRev: stamp.seenRev, ops: [addAsset(10_000 + i)] }), undefined, meta)) as { rev: number; seenThrough?: number };
      expect(answer.seenThrough).toBe(answer.rev);
      cursors.advance(stamp, answer.seenThrough!);
      g = (await generation());
    }
    expect(cursorOf(A)?.rev).toBe(await head());
  });
});

