// The seen-rev stamp (arch D41, #303; plan `2026-11-23-arch-seen-rev.md` Task 4): the chain
// stamps an `agent` or `mcp` principal's `tx.commit` (a dry run too) with the cursor the server
// keeps for its author on the branch, replacing what the client sent; with no cursor the write is
// blind (its base) and only a committed write seeds the row. Every other principal keeps what it
// sent. A real `control.db`; the chain over a recording `tx.commit` handler.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type FinError, isDryRunCommit, type Principal, type Scope } from "@finisher/contracts";
import { Effect, Exit } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import type { ReadCursors } from "../src/agent/read-cursors.ts";
import { AgentStore } from "../src/agent/store.ts";
import { seedFirstWrite } from "../src/branch-seen.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { finError } from "../src/errors.ts";
import { LOCAL } from "../src/principal.ts";
import { chainHarness } from "./support/chain-harness.ts";

const P = "01aaaaaaaaaaaaaaaaaaaaaaaa";
const SCOPES: Scope[] = ["server.read", "project.read", "project.write"];
const AGENT: Principal = { kind: "agent", id: "01agent000000000000000000a", scopes: SCOPES, projects: [P], branches: "*", human: false };
const MCP: Principal = { ...AGENT, kind: "mcp", id: "01mcp00000000000000000000a" };
const G = { incarnation: "inc", n: 0 };
const BRANCH_ID = "br1";
/** Branch references resolve to `br1` (`main`) or to themselves. */
const projects: ChainProjects = { isOpen: () => true, dirOf: () => undefined, resolveBranch: (_p, ref) => Effect.succeed(ref === "main" ? BRANCH_ID : ref), branches: () => Effect.succeed([]) };

let dir: string;
let control: ControlStore;
let cursors: ReadCursors;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "chain-seen-"));
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  const clock = manualClock(Date.now());
  cursors = new AgentStore(control, dir, clock, systemIds(clock)).cursors;
});

afterEach(async () => {
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

/**
 * A chain whose `tx.commit` records what reached it, refuses txId `refused`, and seeds as the real
 * handler does. `stamps: false`: a chain built without read cursors (`deps.seen` unset).
 */
function harness(stamps = true) {
  const reached: Array<{ payload: { tx: Record<string, unknown> }; options: Record<string, unknown> }> = [];
  const seen = stamps ? { seen: { cursorOf: (a: string, p: string, b: string) => cursors.get(a, p, b), resolveBranch: projects.resolveBranch } } : {};
  const h = chainHarness({ 1: AGENT, 2: MCP, 3: LOCAL }, { projects, ...seen }, () => ({
    "tx.commit": (payload: { tx: Record<string, unknown> }, options: Record<string, unknown>) => {
      reached.push({ payload, options });
      // A store with no other author: the write commits at base + 1, and that is its `seenThrough`.
      const plan = isDryRunCommit(payload);
      const answer = payload.tx.txId === "refused" ? Effect.fail(finError("CONFLICT", "refused")) : Effect.succeed(plan ? { ok: true } : { ok: true, seenThrough: (payload.tx.baseRev as number) + 1 });
      return Effect.tap(answer, (a) => seedFirstWrite(cursors, options, plan, a));
    },
  }));
  const commit = async (client: number, tx: Record<string, unknown>, more: Record<string, unknown> = {}) => {
    const exit = await h.call(client, "tx.commit", { projectId: P, tx: { txId: "t1", author: "x", branch: "main", baseRev: 7, schemaVersion: 2, ops: [], ...tx }, generation: G, ...more });
    return { exit, last: reached.at(-1)! };
  };
  return { commit };
}

const authorOf = (p: Principal) => `${p.kind}:${p.id}`;
const seenOf = (options: Record<string, unknown>) => options.seen as Record<string, unknown> | undefined;

describe("the seen-rev stamp", () => {
  test("agent_commit_is_stamped_from_the_cursor", async () => {
    const { commit } = harness();
    for (const [client, p] of [[1, AGENT], [2, MCP]] as const) {
      cursors.seed(authorOf(p), P, BRANCH_ID, { rev: 3, generation: G });
      const { exit, last } = await commit(client, {});
      expect(Exit.isSuccess(exit)).toBe(true);
      expect(last.payload.tx.seenRev).toBe(3);
      expect(seenOf(last.options)).toEqual({ author: authorOf(p), projectId: P, branch: BRANCH_ID, seenRev: 3, seenGeneration: G, first: false });
    }
  });

  test("client_sent_seen_rev_is_replaced", async () => {
    const { commit } = harness();
    cursors.seed(authorOf(AGENT), P, BRANCH_ID, { rev: 3, generation: G });
    expect((await commit(1, { seenRev: 99 })).last.payload.tx.seenRev).toBe(3);
    // With no cursor too: the stamp is the base, never the client's value.
    expect((await commit(2, { seenRev: 99 })).last.payload.tx.seenRev).toBe(7);
  });

  test("first_write_is_stamped_with_its_base_and_seeds_the_row", async () => {
    const { commit } = harness();
    const { exit, last } = await commit(1, {});
    expect(Exit.isSuccess(exit)).toBe(true);
    expect(last.payload.tx.seenRev).toBe(7);
    expect(seenOf(last.options)).toMatchObject({ seenRev: 7, seenGeneration: G, first: true });
    // Seeded by the own-records rule: at the commit's `seenThrough` (its own record, 8).
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)).toEqual({ rev: 8, generation: G });
    // The next write is stamped from the row.
    expect(seenOf((await commit(1, { txId: "t2", baseRev: 9 })).last.options)).toMatchObject({ seenRev: 8, first: false });
  });

  test("own_commits_advance_the_cursor", async () => {
    // #634 (plan Task 4 point 8): a committed write moves its author's cursor to its
    // `seenThrough` by the ack rule; a dry run and a refusal move nothing.
    const { commit } = harness();
    cursors.seed(authorOf(AGENT), P, BRANCH_ID, { rev: 7, generation: G });
    await commit(1, { txId: "d", baseRev: 7 }, { dryRun: true });
    await commit(1, { txId: "refused", baseRev: 7 });
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)?.rev).toBe(7);
    await commit(1, { txId: "t2", baseRev: 7 });
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)?.rev).toBe(8);
    await commit(1, { txId: "t3", baseRev: 8 });
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)?.rev).toBe(9);
  });

  test("deduped_answer_moves_nothing", async () => {
    // An answer without `seenThrough` (a retry of a committed txId, a plan) moves nothing.
    const options = { guard: { denyBranches: [] }, principal: AGENT, seen: { author: authorOf(AGENT), projectId: P, branch: BRANCH_ID, seenRev: 7, seenGeneration: G, first: true } };
    await Effect.runPromise(seedFirstWrite(cursors, options, false, {}));
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)).toBeUndefined();
    await Effect.runPromise(seedFirstWrite(cursors, options, true, { seenThrough: 9 }));
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)).toBeUndefined();
  });

  test("person_commit_keeps_what_it_sent", async () => {
    const { commit } = harness();
    cursors.seed(authorOf(LOCAL), P, BRANCH_ID, { rev: 3, generation: G });
    const sent = await commit(3, { seenRev: 5 });
    expect(sent.last.payload.tx.seenRev).toBe(5);
    expect(seenOf(sent.last.options)).toBeUndefined();
    const none = await commit(3, {});
    expect("seenRev" in none.last.payload.tx).toBe(false);
    expect(cursors.get(authorOf(LOCAL), P, BRANCH_ID)).toEqual({ rev: 3, generation: G });
  });

  test("dry_run_is_stamped_too", async () => {
    const { commit } = harness();
    cursors.seed(authorOf(AGENT), P, BRANCH_ID, { rev: 4, generation: G });
    const { last } = await commit(1, { seenRev: 1 }, { dryRun: true });
    expect(last.payload.tx.seenRev).toBe(4);
    expect(seenOf(last.options)).toMatchObject({ seenRev: 4, first: false });
  });

  test("dry_run_and_refused_first_write_seed_nothing", async () => {
    const { commit } = harness();
    const dry = await commit(1, {}, { dryRun: true });
    expect(seenOf(dry.last.options)).toMatchObject({ seenRev: 7, first: true });
    const refused = await commit(1, { txId: "refused" });
    expect((Exit.findErrorOption(refused.exit) as { value: FinError }).value.code).toBe("CONFLICT");
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)).toBeUndefined();
  });

  test("stale_generation_rides_with_the_stamp", async () => {
    // A row read before a rewind: the stamp carries its own generation, so the store, comparing
    // it with the branch's under its write lock (Task 3), refuses `HISTORY_REWOUND` (asserted end
    // to end in `agent-session-seen.test.ts`); the chain never swaps in the commit's generation.
    const { commit } = harness();
    const before = { incarnation: "inc", n: 3 };
    cursors.seed(authorOf(AGENT), P, BRANCH_ID, { rev: 3, generation: before });
    const { last } = await commit(1, {});
    expect(seenOf(last.options)).toMatchObject({ seenRev: 3, seenGeneration: before, first: false });
  });

  test("without_read_cursors_a_kept_principals_seen_rev_is_dropped", async () => {
    // Fail closed (#634 item 8): a chain with no cursors stamps nothing, and never passes on the
    // `seenRev` an agent chose; a person's stays its own.
    const { commit } = harness(false);
    for (const client of [1, 2]) {
      const { last } = await commit(client, { seenRev: 99 });
      expect("seenRev" in last.payload.tx).toBe(false);
      expect(seenOf(last.options)).toBeUndefined();
    }
    expect((await commit(3, { seenRev: 5 })).last.payload.tx.seenRev).toBe(5);
  });

  test("a_first_write_seeds_even_when_what_follows_the_commit_fails", async () => {
    // #634 item 7: the handler seeds before it vets the commit, so a vet failure after the
    // commit cannot leave the author's next write blind again.
    const options = { guard: { denyBranches: [] }, principal: AGENT, seen: { author: authorOf(AGENT), projectId: P, branch: BRANCH_ID, seenRev: 7, seenGeneration: G, first: true } };
    const exit = await Effect.runPromiseExit(seedFirstWrite(cursors, options, false, { seenThrough: 8 }, Effect.fail(finError("INTERNAL", "vet failed"))));
    expect(Exit.isFailure(exit)).toBe(true);
    expect(cursors.get(authorOf(AGENT), P, BRANCH_ID)).toEqual({ rev: 8, generation: G });
  });

  test("a_payload_the_stamp_cannot_read_still_loses_a_kept_principals_seen_rev", async () => {
    // #634 review: `stampSeen` answers nothing for a tx without a branch reference (the store
    // refuses it); the chain still drops the `seenRev` an agent sent (`seen.ts`'s promise).
    const { commit } = harness();
    for (const client of [1, 2]) {
      const { last } = await commit(client, { branch: undefined, seenRev: 99 });
      expect("seenRev" in last.payload.tx).toBe(false);
      expect(seenOf(last.options)).toBeUndefined();
    }
    expect((await commit(3, { branch: undefined, seenRev: 5 })).last.payload.tx.seenRev).toBe(5);
  });
});
