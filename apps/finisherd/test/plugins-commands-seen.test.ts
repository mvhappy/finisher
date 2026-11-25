// Plugin commands carry the invoker's `seenRev` (arch D41, #303; plan
// `2026-11-23-arch-seen-rev.md` Task 5): the host reads an `agent` or `mcp` invoker's read cursor
// once, beside the snapshot pin, and passes it in the trusted host options of the nested commit;
// the chain stamps from it, never from the table again, and a client cannot set it. A person's
// payload `seenRev` is its own, judged at the payload's `seenGeneration` (#690), else at the
// pinned snapshot's generation; a recorded rewind (`recordRewindForTest`) is real. The store judges the
// write (plan Task 3; #634): a refusal is `outcome: conflict` with the `CONFLICT`'s details, a dry
// run too. The probe under the real plugin host, job engine, project registry and chain
// (`plugin-command-rig.ts`), with read cursors in a real `control.db`.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { JobView, Principal } from "@finisher/contracts";
import { defaultScopes } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore } from "../src/agent/store.ts";
import { branchSeenHandlers, type SeenSummary } from "../src/branch-seen.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { hostCommitOf } from "../src/plugins/host/commit-channel.ts";
import { keyTmpDir } from "../src/plugins/host/keys.ts";
import { LOCAL } from "../src/principal.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { type CommandRig, commandRig, errorOf, value } from "./support/plugin-command-rig.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ID = "@test/probe";
const MCP_ID = "01mcp00000000000000000000a";
const MCP: Principal = { kind: "mcp", id: MCP_ID, scopes: defaultScopes("local").filter((s) => s.startsWith("project.") || s.startsWith("plugin.read")), projects: "*", branches: "*", human: false };
const AUTHOR = `mcp:${MCP_ID}`;
const ARGS = {
  type: "object",
  properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 }, read: { type: "boolean" }, waitFor: { type: "string", pattern: "^[a-z]+$" } },
  required: ["op"],
  additionalProperties: false,
};

const cleanups: Array<() => Promise<void> | void> = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

type Rig = CommandRig & { control: ControlStore; cursors: AgentStore["cursors"]; main: string; edit(more?: Record<string, unknown>, args?: Record<string, unknown>): ReturnType<CommandRig["run"]> };

async function rig(): Promise<Rig> {
  const dir = mkdtempSync(join(tmpdir(), "plugin-seen-"));
  const control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  const clock = manualClock(Date.now());
  const cursors = new AgentStore(control, dir, clock, systemIds(clock)).cursors;
  cleanups.push(async () => {
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });
  const r = await commandRig({
    id: ID,
    cleanups,
    cursors,
    grants: [{ perm: "project:read" }, { perm: "project:write" }],
    place: (full) => {
      cpSync(FIXTURE, full, { recursive: true });
      const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
      writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, messages: "messages", locales: ["en"], contributes: { commands: [{ name: "edit", title: "cmd.edit", args: ARGS, writes: true }] } }));
      mkdirSync(join(full, "messages"));
      writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.edit": "Edit" }));
    },
    setup: [() => tx("t-asset", 0, [addAsset()]), (_rev, ids) => tx("t-base", 1, [insert(0, 5, ids["$a"])])],
  });
  const main = await Effect.runPromise(r.projects.resolveBranch(r.projectId, "main"));
  const edit = (more: Record<string, unknown> = {}, args: Record<string, unknown> = {}) => r.run("edit", { op: "command", out: JSON.stringify({ kind: "tx", ops: [insert(5, 5, r.ids["$a"])] }), ...args }, more);
  return Object.assign(r, { control, cursors, main, edit });
}

const generation = async (r: Rig) => (await Effect.runPromise(r.projects.snapshot(r.projectId, "main"))).generation as { incarnation: string; n: number };
const last = (r: Rig) => r.commits.at(-1)!;
const seenOf = (r: Rig) => last(r).options.seen as Record<string, unknown> | undefined;

describe("plugin commands carry the invoker's seenRev", () => {
  test("agent_invoked_command_is_judged_from_its_cursor", async () => {
    const r = await rig();
    r.as(MCP);
    const g = await generation(r);
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: 1, generation: g });
    value(await r.edit());
    expect(seenOf(r)).toEqual({ author: AUTHOR, projectId: r.projectId, branch: r.main, seenRev: 1, seenGeneration: g, first: false });
    expect(last(r).payload.tx.seenRev).toBe(1);
  });

  test("agent_invoked_command_is_judged_from_its_cursor: another author's change since is a conflict naming it", async () => {
    const r = await rig();
    r.as(MCP);
    const read = await r.head();
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: read, generation: await generation(r) });
    // Another author puts a clip where the command will (after the agent's read).
    await r.commit(tx("t-other", read, [insert(5, 2, r.ids["$a"])]));
    const out = value(await r.edit());
    expect(out).toMatchObject({ outcome: "conflict", rev: read + 1 });
    expect(out.details).toMatchObject({ seen: { seenRev: read, head: read + 1 } });
    const conflicts = (out.details as { conflicts: Array<{ details: { since: { rev: number; author: string } } }> }).conflicts;
    expect(conflicts[0]!.details.since).toMatchObject({ rev: read + 1, author: "test" });
    // Nothing committed, nothing moved.
    expect(await r.head()).toBe(read + 1);
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)?.rev).toBe(read);
  });

  test("own_cursor_at_head_commits", async () => {
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: head, generation: await generation(r) });
    expect(value(await r.edit())).toMatchObject({ outcome: "accepted", rev: head + 1 });
    expect(seenOf(r)).toMatchObject({ seenRev: head, first: false });
  });

  test("a first command write is blind: stamped with the pin and seeds the cursor at its own record", async () => {
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    value(await r.edit());
    expect(seenOf(r)).toMatchObject({ seenRev: head, first: true });
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)?.rev).toBe(head + 1);
  });

  test("the host's pinned commit moves the cursor by the own-records rule", async () => {
    // #634: the command's commit answers `seenThrough`; the row moves there against its own
    // value (a read during the run that went further wins).
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: head, generation: await generation(r) });
    expect(value(await r.edit())).toMatchObject({ outcome: "accepted", rev: head + 1 });
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)?.rev).toBe(head + 1);
  });

  test("person_payload_seen_rev_is_used", async () => {
    const r = await rig();
    r.as(LOCAL);
    const head = await r.head();
    // A person keeps its own: no stamp, the payload's value in the transaction, read at the
    // pinned snapshot's generation (else the store would refuse it `INVALID_OP`).
    expect(value(await r.edit({ seenRev: head }))).toMatchObject({ outcome: "accepted", rev: head + 1 });
    expect(seenOf(r)).toBeUndefined();
    expect(last(r).payload.tx.seenRev).toBe(head);
    // And it is judged: another author's record since the person's `seenRev` refuses.
    await r.commit(tx("t-other", head + 1, [insert(10, 2, r.ids["$a"])]));
    expect(value(await r.run("edit", { op: "command", out: JSON.stringify({ kind: "tx", ops: [insert(10, 1, r.ids["$a"])] }) }, { seenRev: head + 1 }))).toMatchObject({ outcome: "conflict" });
  });

  test("a person's blind seenRev (the head fin saw) is judged at the host's pin", async () => {
    // #690: a `fin @<id>` run whose file cursor is of another generation sends the head it sees
    // (`seen_write::for_plugin`), with no generation; the host judges it at its pin's.
    const r = await rig();
    r.as(LOCAL);
    // Another author's record before the run: the head fin sees takes it in, so it is no conflict.
    const read = await r.head();
    await r.commit(tx("t-before", read, [insert(5, 2, r.ids["$a"])]));
    const blind = await r.head();
    const g = await generation(r);
    expect(value(await r.edit({ seenRev: blind }))).toMatchObject({ outcome: "accepted", rev: blind + 1 });
    expect(last(r).payload.tx.seenRev).toBe(blind);
    expect(seenOf(r)).toBeUndefined();
    expect(hostCommitOf(last(r).options)).toMatchObject({ seenGeneration: g });
    // Another author's record after the person's blind head is judged: a run sent at the head it
    // saw then (blind + 1) is a conflict naming that record.
    await r.commit(tx("t-after", blind + 1, [insert(20, 2, r.ids["$a"])]));
    const after = value(await r.run("edit", { op: "command", out: JSON.stringify({ kind: "tx", ops: [insert(20, 1, r.ids["$a"])] }) }, { seenRev: blind + 1 }));
    expect(after).toMatchObject({ outcome: "conflict", rev: blind + 2, details: { seen: { seenRev: blind + 1, head: blind + 2 } } });
    expect(hostCommitOf(last(r).options)).toMatchObject({ seenGeneration: g });
    expect(await r.head()).toBe(blind + 2);
  });

  test("agent_payload_seen_rev_is_ignored", async () => {
    const r = await rig();
    r.as(MCP);
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: 1, generation: await generation(r) });
    value(await r.edit({ seenRev: await r.head() }));
    expect(seenOf(r)).toMatchObject({ seenRev: 1 });
    expect(last(r).payload.tx.seenRev).toBe(1);
  });

  test("an agent's payload seenGeneration is ignored, as its seenRev is", async () => {
    const r = await rig();
    r.as(MCP);
    const g = await generation(r);
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: 1, generation: g });
    // A generation of no history at all would be HISTORY_REWOUND if it reached the store.
    expect(value(await r.edit({ seenRev: await r.head(), seenGeneration: { incarnation: "other", n: 0 } }))).toMatchObject({ outcome: "accepted" });
    expect(seenOf(r)).toMatchObject({ seenRev: 1, seenGeneration: g });
    expect(hostCommitOf(last(r).options)).not.toHaveProperty("seenGeneration");
  });

  describe("a person's payload seenGeneration (#690)", () => {
    /** Records a rewind of `main` from `fromRev`, as an import would: the generation moves on. */
    const rewind = (r: Rig, fromRev: number) => Effect.runPromise(r.projects.on<number>(r.projectId, async (e) => String(e.recordRewindForTest(r.main, fromRev))));
    const at = (r: Rig, x: number, seenRev: number, seenGeneration?: unknown) => r.run("edit", { op: "command", out: JSON.stringify({ kind: "tx", ops: [insert(x, 1, r.ids["$a"])] }) }, { seenRev, ...(seenGeneration === undefined ? {} : { seenGeneration }) });

    test("a stale cursor at or above a rewind since is HISTORY_REWOUND {seenRev}", async () => {
      const r = await rig();
      r.as(LOCAL);
      const read = await r.head();
      const g0 = await generation(r);
      await rewind(r, read);
      expect((await generation(r)).n).toBe(g0.n + 1);
      expect(errorOf(await at(r, 5, read, g0))).toMatchObject({ code: "HISTORY_REWOUND", details: { seenRev: read } });
      expect(await r.head()).toBe(read);
      // At the pin's generation (the payload carrying none) the same rev would be judged.
      expect(value(await at(r, 5, read))).toMatchObject({ outcome: "accepted", rev: read + 1 });
    });

    test("a stale cursor below every rewind since is judged and names the other author", async () => {
      const r = await rig();
      r.as(LOCAL);
      const read = await r.head();
      const g0 = await generation(r);
      // Another author's record after the person's read, then a rewind above the read.
      await r.commit(tx("t-other", read, [insert(5, 2, r.ids["$a"])]));
      await rewind(r, read + 1);
      const out = value(await at(r, 5, read, g0));
      expect(out).toMatchObject({ outcome: "conflict", rev: read + 1, details: { seen: { seenRev: read, head: read + 1 } } });
      const conflicts = (out.details as { conflicts: Array<{ details: { since: { rev: number; author: string } } }> }).conflicts;
      expect(conflicts[0]!.details.since).toMatchObject({ rev: read + 1, author: "test" });
      expect(hostCommitOf(last(r).options)).toMatchObject({ seenGeneration: g0 });
      expect(await r.head()).toBe(read + 1);
    });

    test("the payload's generation, not the pin's, goes to the store (a rewind between fin's snapshot and the pin)", async () => {
      const r = await rig();
      r.as(LOCAL);
      const read = await r.head();
      // `fin` read the branch at g0; the rewind lands before the host pins its snapshot.
      const g0 = await generation(r);
      await rewind(r, read + 1);
      const pinned = await generation(r);
      expect(pinned).not.toEqual(g0);
      expect(value(await at(r, 5, read, g0))).toMatchObject({ outcome: "accepted", rev: read + 1 });
      expect(last(r).payload.tx.seenRev).toBe(read);
      expect(hostCommitOf(last(r).options)).toMatchObject({ seenGeneration: g0 });
      // Without one, the pin's.
      value(await at(r, 10, read + 1));
      expect(hostCommitOf(last(r).options)).toMatchObject({ seenGeneration: pinned });
    });
  });

  test("dry_run_reports_the_conflict", async () => {
    // The dry run passes the chain with the same stamp as the commit would and the store plans
    // it (#634): a first write is blind and plans clean; nothing is committed or seeded.
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    expect(value(await r.edit({ dryRun: true }))).toMatchObject({ outcome: "data", dryRun: true, rev: head });
    expect(seenOf(r)).toMatchObject({ seenRev: head, first: true });
    expect(hostCommitOf(last(r).options)).toMatchObject({ dryRun: true });
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)).toBeUndefined();
    // Another author's change since the agent's read: the dry run is the same conflict.
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: head, generation: await generation(r) });
    await r.commit(tx("t-other", head, [insert(5, 2, r.ids["$a"])]));
    const dry = value(await r.edit({ dryRun: true }));
    expect(dry).toMatchObject({ outcome: "conflict", rev: head + 1 });
    expect((dry.details as { seen?: unknown }).seen).toMatchObject({ seenRev: head });
    expect(await r.head()).toBe(head + 1);
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)?.rev).toBe(head);
  });

  test("a_read_during_the_run_does_not_move_the_commands_cursor", async () => {
    const r = await rig();
    r.as(MCP);
    const g = await generation(r);
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: 1, generation: g });
    const running = r.edit({}, { waitFor: "go", read: true });
    let job: JobView | undefined;
    for (let i = 0; i < 400 && job === undefined; i++) {
      job = r.engine.list({ limit: 50 }).jobs.find((j) => j.kind === "plugin.command" && j.state === "running");
      if (job === undefined) await new Promise((x) => setTimeout(x, 25));
    }
    expect(job).toBeDefined();
    // The agent reads the branch at its head while the plugin runs: `branch.seen`, then its ack.
    const head = await r.head();
    const reads = branchSeenHandlers({
      guard: (_tag, self) => self,
      principalOf: () => MCP,
      authorOf: () => AUTHOR,
      cursors: r.cursors,
      resolveBranch: r.projects.resolveBranch,
      summary: (projectId, b, from, upTo, reader) => r.projects.on(projectId, (e) => e.branchSeen(b, from, upTo, reader)) as Effect.Effect<SeenSummary, never>,
    });
    const answer = await Effect.runPromise(reads["branch.seen"]({ projectId: r.projectId, branch: "main", upTo: head }, {}));
    expect(answer).toMatchObject({ kept: true, from: 1, through: head });
    expect(await Effect.runPromise(reads["branch.seen.ack"]({ projectId: r.projectId, branch: "main", receipt: answer.receipt }, {}))).toEqual({ moved: true, rev: head });
    writeFileSync(join(keyTmpDir(r.serverData, r.host.warmKeyOf(job!)), "go"), "");
    value(await running);
    // The commit is stamped with the cursor of the invocation.
    expect(seenOf(r)).toMatchObject({ seenRev: 1, first: false });
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)?.rev).toBe(head);
  });

  test("client_options_cannot_carry_a_pinned_cursor", async () => {
    const r = await rig();
    r.as(MCP);
    const g = await generation(r);
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: 1, generation: g });
    // A pinned cursor rides only under the host's symbol: a plain field is no host commit.
    expect(hostCommitOf({ seen: { branch: r.main, cursor: { rev: 99, generation: g } } })).toBeUndefined();
    // A client's own `tx.commit` naming one anywhere in its payload is stamped from the table.
    const head = await r.head();
    // The store judges it from rev 1: the base clip `t-base` put at 0 s is in its window, and an
    // insert at 0 s moves it, so the write is refused naming that record (the agent never read it).
    const sent = await r.call("tx.commit", { projectId: r.projectId, generation: g, seen: { branch: r.main, cursor: { rev: head } }, tx: { ...tx("t-client", head, [insert(0, 1, r.ids["$a"])]), seenRev: head } });
    expect(errorOf(sent)).toMatchObject({ code: "CONFLICT", details: { seen: { seenRev: 1, baseRev: head, head } } });
    expect((errorOf(sent)!.details as { conflicts: Array<{ details: { since: unknown } }> }).conflicts[0]!.details.since).toMatchObject({ rev: head, author: "test" });
    expect(await r.head()).toBe(head);
    expect(seenOf(r)).toMatchObject({ seenRev: 1, first: false });
    expect(last(r).payload.tx.seenRev).toBe(1);
    expect(hostCommitOf(last(r).options)).toBeUndefined();
  });

  test("a cursor of a rewound line is the RPC's HISTORY_REWOUND, not an outcome", async () => {
    // Only a CONFLICT is `outcome: conflict` (#634 review); a rewound cursor says "read again".
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: head, generation: { incarnation: "rewound", n: 0 } });
    expect(errorOf(await r.edit())).toMatchObject({ code: "HISTORY_REWOUND", details: { seenRev: head } });
    expect(await r.head()).toBe(head);
  });
});

