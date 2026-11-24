// Plugin commands carry the invoker's `seenRev` (arch D41, #303; plan
// `2026-11-23-arch-seen-rev.md` Task 5): the host reads an `agent` or `mcp` invoker's read cursor
// once, beside the snapshot pin, and passes it in the trusted host options of the nested commit;
// the chain stamps from it, never from the table again, and a client cannot set it. A person's
// payload `seenRev` is its own. The probe under the real plugin host, job engine, project
// registry and chain (`plugin-command-rig.ts`), with read cursors in a real `control.db`.
//
// The store does not judge `seenRev` before schema 9 and plan Task 3 (`STORE_TAKES_SEEN_REV`),
// so these tests check the stamp each commit carries; the refusals themselves are `todo`.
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
import { STORE_TAKES_SEEN_REV } from "../src/chain/seen.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { hostCommitOf } from "../src/plugins/host/commit-channel.ts";
import { keyTmpDir } from "../src/plugins/host/keys.ts";
import { LOCAL } from "../src/principal.ts";
import { addAsset, insert, tx } from "./support/ndjson-client.ts";
import { type CommandRig, commandRig, value } from "./support/plugin-command-rig.ts";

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
    expect(last(r).payload.tx.seenRev).toBe(STORE_TAKES_SEEN_REV ? 1 : undefined);
  });

  test.todo("agent_invoked_command_is_judged_from_its_cursor: another author's change since is `conflict` with `since.author` (needs schema 9 and plan Task 3)");

  test("own_cursor_at_head_commits", async () => {
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: head, generation: await generation(r) });
    expect(value(await r.edit())).toMatchObject({ outcome: "accepted", rev: head + 1 });
    expect(seenOf(r)).toMatchObject({ seenRev: head, first: false });
  });

  test("a first command write is blind: stamped with the pin and seeds the cursor", async () => {
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    value(await r.edit());
    expect(seenOf(r)).toMatchObject({ seenRev: head, first: true });
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)?.rev).toBe(head);
  });

  test("person_payload_seen_rev_is_used", async () => {
    const r = await rig();
    r.as(LOCAL);
    value(await r.edit({ seenRev: 1 }));
    // A person keeps its own: no stamp, the payload's value in the transaction (once the store takes it).
    expect(seenOf(r)).toBeUndefined();
    expect(last(r).payload.tx.seenRev).toBe(STORE_TAKES_SEEN_REV ? 1 : undefined);
  });

  test("agent_payload_seen_rev_is_ignored", async () => {
    const r = await rig();
    r.as(MCP);
    r.cursors.seed(AUTHOR, r.projectId, r.main, { rev: 1, generation: await generation(r) });
    value(await r.edit({ seenRev: await r.head() }));
    expect(seenOf(r)).toMatchObject({ seenRev: 1 });
    expect(last(r).payload.tx.seenRev).toBe(STORE_TAKES_SEEN_REV ? 1 : undefined);
  });

  test("dry_run_reports_the_conflict", async () => {
    // The dry run passes the chain with the same stamp as the commit would (the store's
    // `conflict` for it is plan Task 3's); nothing is committed or seeded.
    const r = await rig();
    r.as(MCP);
    const head = await r.head();
    expect(value(await r.edit({ dryRun: true }))).toMatchObject({ outcome: "data", dryRun: true, rev: head });
    expect(seenOf(r)).toMatchObject({ seenRev: head, first: true });
    expect(hostCommitOf(last(r).options)).toMatchObject({ dryRun: true });
    expect(r.cursors.get(AUTHOR, r.projectId, r.main)).toBeUndefined();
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
    // The agent reads the branch at its head while the plugin runs (its ack moved the cursor).
    const head = await r.head();
    r.control.db.prepare("UPDATE read_cursors SET rev = ? WHERE author = ?").run(head, AUTHOR);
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
    value(await r.call("tx.commit", { projectId: r.projectId, generation: g, seen: { branch: r.main, cursor: { rev: head } }, tx: { ...tx("t-client", head, [insert(0, 1, r.ids["$a"])]), seenRev: head } }));
    expect(seenOf(r)).toMatchObject({ seenRev: 1, first: false });
    expect(hostCommitOf(last(r).options)).toBeUndefined();
  });
});
