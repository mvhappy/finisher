// Plugin commands through a whole server in this process (sp8b Task 9 review): `server.ts`'s
// `serve`, so the real `HandlersLive`, `PluginCommandsTag`, plugin host, job engine, chain and
// agent runtime. The test-only probe (`fixtures/plugins/probe`) is installed and enabled by
// writing its rows into the running server's `control.db` (the registry reads them on each
// ask), as `@test/probe` (a registry plugin) and `@dev/probe` (a developer plugin, Decision 19).
// Then a `local` client and an agent session's credential run its commands.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Rule } from "@finisher/contracts";
import type { PluginCommandList, PluginCommandRunResult } from "@finisher/core-types";
import { serverIdentity } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { openControlStore } from "../src/control/db.ts";
import { PluginTables } from "../src/plugins/tables.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { entries } from "./support/agent-journal.ts";
import { addAsset, commit, confirmed, insert, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const FIXTURE = join(dirname(fileURLToPath(import.meta.url)), "fixtures", "plugins", "probe");
const ARGS = {
  type: "object",
  properties: { op: { type: "string", enum: ["command"] }, out: { type: "string", maxLength: 100000 }, read: { type: "boolean" } },
  required: ["op"],
  additionalProperties: false,
};
const COMMANDS = [
  { name: "edit", title: "cmd.edit", args: ARGS, writes: true },
  { name: "look", title: "cmd.look", args: ARGS },
];
const txOut = (ops: unknown[]): string => JSON.stringify({ kind: "tx", ops });
/** The ids of the server's plugin.command jobs. */
const commandJobs = async (c: NdjsonClient): Promise<string[]> => ok<{ jobs: Array<{ id: string }> }>(await c.call("jobs.list", { kind: "plugin.command" })).jobs.map((j) => j.id).sort();

let dir: string;
let server: AgentServer;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "plugin-cmds-server-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
});

/** Installs the probe as `id` (`source`) in the running server's store and control.db, enabled with read and write grants. */
async function installProbe(id: string, source: "registry" | "dev"): Promise<void> {
  const sd = server.serverData;
  const rel = `store/${id}/1.0.0-t`;
  const full = join(sd, "plugins", ...rel.split("/"));
  mkdirSync(dirname(full), { recursive: true });
  cpSync(FIXTURE, full, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, id, messages: "messages", locales: ["en"], contributes: { commands: COMMANDS } }));
  mkdirSync(join(full, "messages"));
  writeFileSync(join(full, "messages", "en.json"), JSON.stringify({ "cmd.edit": "Edit", "cmd.look": "Look" }));
  const control = openControlStore(sd, { serverId: serverIdentity(sd).id, checkpoint: false });
  try {
    const tables = new PluginTables(control);
    // A developer plugin runs from its own folder: its `dir` is that folder's real path (Task 11).
    tables.addPlugin({ id, version: "1.0.0", source, treeHash: "t", dir: source === "dev" ? realpathSync(full) : rel, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
    tables.setGrants(id, "1.0.0", [JSON.stringify({ perm: "project:read" }), JSON.stringify({ perm: "project:write" })], "console:console", 0);
  } finally {
    await control.close();
  }
}

/** The asset's whole id: minted ids carry a device tag, so a bare `a1` names nothing. */
let asset = "";

async function setUp() {
  await server.start();
  await installProbe("@test/probe", "registry");
  await installProbe("@dev/probe", "dev");
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(dir, "P"), name: "P", rate: "30" })).projectId;
  asset = ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx("01T00000000000000000000001", 0, [addAsset()]))).bindings["$a"]!;
  ok(await commit(local, projectId, tx("01T00000000000000000000002", 1, [insert(0, 5, asset)])));
  return { local, projectId };
}

const run = (c: NdjsonClient, projectId: string, name: string, out: string, more: Record<string, unknown> = {}, args: Record<string, unknown> = {}) =>
  c.call("plugin.command.run", { projectId, name, args: { op: "command", out, ...args }, ...more });

describe("plugin commands on a server", () => {
  test("handlers_live_runs_and_commits: the real handlers list, run, dry-run and commit with via", async () => {
    const { local, projectId } = await setUp();
    const list = ok<PluginCommandList>(await local.call("plugin.commands", {}));
    // A person sees the developer plugin's commands too.
    expect(list.commands.map((c) => c.name)).toEqual(["plugin:@dev/probe/edit", "plugin:@dev/probe/look", "plugin:@test/probe/edit", "plugin:@test/probe/look"]);
    const data = ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/look", '{"kind":"data","value":{"n":1}}'));
    expect(data).toEqual({ outcome: "data", data: { n: 1 } });
    const ops = [insert(5, 5, asset)];
    const dry = ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/edit", txOut(ops), { dryRun: true }));
    expect(dry).toMatchObject({ outcome: "data", dryRun: true, rev: 2 });
    const done = ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/edit", txOut(ops)));
    expect(done).toMatchObject({ outcome: "accepted", rev: 3 });
    const got = ok<{ kind: string; record: { tx: { via?: unknown; author: string } } }>(await local.call("tx.get", { projectId, txId: done.txId })).record;
    expect(got.tx.via).toEqual({ plugin: "@test/probe@1.0.0", command: "edit" });
    // A person's command keeps the author it always had (#339: `stampedAuthor` names none for local).
    expect(got.tx.author).toMatch(/^local:/);
    expect(code(await run(local, projectId, "plugin:@test/probe/nope", "{}"))).toBe("PLUGIN_NOT_FOUND");
  });

  test("agent_session_runs_on_its_own_branch: session-root reach, dev plugins hidden, rules see the plugin command", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId);
    const root = opened.session.rootBranch!;
    const a = await server.agent(opened.credentialPath);
    // Developer plugins are never listed to, nor run by, an agent (Decision 19); the list needs
    // only `project.read`, which every session holds.
    const list = ok<PluginCommandList>(await a.call("plugin.commands", {}));
    expect(list.commands.map((c) => c.name)).toEqual(["plugin:@test/probe/edit", "plugin:@test/probe/look"]);
    expect(code(await run(a, projectId, "plugin:@dev/probe/look", '{"kind":"data","value":1}'))).toBe("PLUGIN_NOT_FOUND");
    // On its own branch the command commits; on `main` (outside its subtree) it is refused.
    const ops = [insert(5, 5, asset)];
    const mine = ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/edit", txOut(ops), { branch: root }));
    expect(mine.outcome).toBe("accepted");
    // The command's record carries the author `auth.whoami` names for the session (D3, #339).
    const stamped = ok<{ author?: string }>(await a.call("auth.whoami", {})).author;
    const record = ok<{ kind: string; record: { tx: { author: string } } }>(await local.call("tx.get", { projectId, txId: mine.txId })).record;
    expect(stamped).toBe(record.tx.author);
    expect(stamped).toBe(`agent:editor:${opened.session.id}`);
    // Refused before its snapshot is read or a job runs (#532), a dry run and an empty transaction alike.
    const jobs = await commandJobs(local);
    for (const [out, more] of [[txOut(ops), {}], [txOut(ops), { dryRun: true }], [txOut([]), {}]] as const) {
      const e = await run(a, projectId, "plugin:@test/probe/edit", out, { branch: "main", ...more });
      expect(e.ok ? undefined : { code: e.error.code, tag: (e.error.details as { tag?: string }).tag }).toEqual({ code: "BRANCH_NOT_ALLOWED", tag: "plugin.command.run" });
    }
    expect(await commandJobs(local)).toEqual(jobs);

    // A rule that asks before `tx.commit`: the host's dry run is a dry run to the policy (no card),
    // the real commit asks a person.
    const owner = await server.console();
    ok<{ rule: Rule }>(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "rpc:tx.commit", sessionId: opened.session.id }));
    server.core.store.startRun(opened.session.id, { trigger: "prompt" });
    const before = server.core.store.approvals(opened.session.id).length;
    const dry = ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/edit", txOut([insert(10, 5, asset)]), { branch: root, dryRun: true }));
    expect(dry).toMatchObject({ outcome: "data", dryRun: true });
    expect(server.core.store.approvals(opened.session.id).length).toBe(before);
    expect(code(await run(a, projectId, "plugin:@test/probe/edit", txOut([insert(10, 5, asset)]), { branch: root }))).toBe("APPROVAL_PENDING");
    // The card names the command of the rule that asked (here the session's `ask rpc:tx.commit`);
    // the plugin command's name comes from the host's `via` and is evaluated with it.
    const card = server.core.store.approvals(opened.session.id).at(-1)!;
    expect((card.subject as { command: string }).command).toBe("rpc:tx.commit");
    // An empty transaction asks as any commit does; its dry run, as any dry run, does not.
    const cards = server.core.store.approvals(opened.session.id).length;
    expect(ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/edit", txOut([]), { branch: root, dryRun: true }))).toMatchObject({ outcome: "data", dryRun: true, ops: [] });
    expect(server.core.store.approvals(opened.session.id).length).toBe(cards);
    expect(code(await run(a, projectId, "plugin:@test/probe/edit", txOut([]), { branch: root }))).toBe("APPROVAL_PENDING");
    expect(server.core.store.approvals(opened.session.id).length).toBe(cards + 1);
    // A deny rule on the plugin's commands holds at its commit too.
    ok(await confirmed(owner, "agent.rules.add", { effect: "deny", command: "plugin:@test/*", sessionId: opened.session.id }));
    expect(code(await run(a, projectId, "plugin:@test/probe/edit", txOut([insert(15, 5, asset)]), { branch: root }))).toBe("RULE_DENIED");
  });

  test("plan_session_runs_read_plugin_command (#21): a read-only command reads the plan session's base branch, and only it", async () => {
    const { local, projectId } = await setUp();
    // A base other than `main`: the session's reach is that branch, not the default one.
    const base = ok<{ branchInfo: { id: string; head: number } }>(await local.call("branch.create", { projectId, txId: "b-base", author: "ann", name: "base", from: "main" })).branchInfo;
    const opened = await open(server.core, local, projectId, { mode: "plan", base: base.id });
    const a = await server.agent(opened.credentialPath);
    // The host's plugin.command job passes the mode (`via`), and its rights reach the base read-only.
    const read = '{"kind":"data","value":{"rev":$REV}}';
    expect(ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/look", read, { branch: base.id }, { read: true }))).toEqual({ outcome: "data", data: { rev: base.head } });
    // Another branch is out of its reach: refused before its snapshot is read or a job runs.
    const before = await commandJobs(local);
    for (const more of [{}, { branch: "main" }]) {
      const e = await run(a, projectId, "plugin:@test/probe/look", read, more, { read: true });
      expect(e.ok ? undefined : e.error.code).toBe("BRANCH_NOT_ALLOWED");
    }
    expect(await commandJobs(local)).toEqual(before);
  });

  test("edit_session_read_command_outside_subtree (#532): refused before its snapshot is read or a job runs", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId);
    const root = opened.session.rootBranch!;
    const a = await server.agent(opened.credentialPath);
    const read = '{"kind":"data","value":{"rev":$REV}}';
    // Its own branch: the command runs.
    expect(ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/look", read, { branch: root }, { read: true })).outcome).toBe("data");
    // A branch inside its subtree (made from its root): the command runs there too.
    const child = ok<{ branchInfo: { id: string } }>(await local.call("branch.create", { projectId, txId: "b-child", author: "ann", name: "child", from: root })).branchInfo;
    expect(ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/look", read, { branch: child.id }, { read: true })).outcome).toBe("data");
    // `main` (outside its subtree), named or by default: refused in read words, and no plugin.command job is submitted.
    const before = await commandJobs(local);
    for (const more of [{}, { branch: "main" }]) {
      const e = await run(a, projectId, "plugin:@test/probe/look", read, more, { read: true });
      expect(e.ok ? undefined : { code: e.error.code, tag: (e.error.details as { tag?: string }).tag, read: e.error.message.includes("may not read") }).toEqual({ code: "BRANCH_NOT_ALLOWED", tag: "plugin.command.run", read: true });
    }
    expect(await commandJobs(local)).toEqual(before);
  });

  test("plan_session_write_plugin_command_refused (#21): a writing command is refused by the chain before it runs; nothing is committed", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId, { mode: "plan" });
    const a = await server.agent(opened.credentialPath);
    const heads = async () => ok<{ branches: Array<{ id: string; head: number }> }>(await local.call("branch.list", { projectId, all: true })).branches.map((b) => [b.id, b.head]);
    const before = await heads();
    const jobs = await commandJobs(local);
    for (const more of [{}, { dryRun: true }]) {
      const e = await run(a, projectId, "plugin:@test/probe/edit", txOut([insert(5, 5)]), more);
      // The plugin has project:write; a writing command escalates to project.write, which a plan
      // session never holds, so the chain refuses it before the host resolves rights or runs anything
      // (behind it, the host's own check would answer PLUGIN_PERMISSION_DENIED: plan rights hold no project.write).
      expect(e.ok ? undefined : { code: e.error.code, details: e.error.details }).toEqual({ code: "SCOPE_DENIED", details: { principal: "agent", scopes: ["project.write"], tag: "plugin.command.run" } });
    }
    // Neither ran the plugin: no plugin.command job was submitted.
    expect(await commandJobs(local)).toEqual(jobs);
    // A read-only command whose answer is a transaction is refused too.
    expect(code(await run(a, projectId, "plugin:@test/probe/look", txOut([insert(5, 5)])))).toBe("PLUGIN_TX_INVALID");
    expect(await heads()).toEqual(before);
  });

  test("command_runs_are_journaled: plugin.command with training args, txId and op counts; refusals too; no raw plugin id", async () => {
    writeFileSync(join(server.serverData, "settings.json"), JSON.stringify({ privacy: { diagnostics: "on", training: "on" } }));
    const { local, projectId } = await setUp();
    const ops = [insert(5, 5, asset), { ...insert(10, 5, asset), id: "$d" }];
    ok(await run(local, projectId, "plugin:@test/probe/edit", txOut(ops), { dryRun: true }));
    const done = ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/edit", txOut(ops)));
    expect(done.outcome).toBe("accepted");
    expect(code(await run(local, projectId, "plugin:@test/probe/nope", "{}"))).toBe("PLUGIN_NOT_FOUND");
    // A transaction with no ops (spec 8 §24.4) commits nothing and its entry claims no commit.
    expect(ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/edit", txOut([])))).toEqual({ outcome: "data", rev: done.rev, ops: [] });
    await server.stop();
    const got = entries(server.serverData, "events").filter((e) => e.kind === "plugin.command");
    expect(got.map((e) => [e.payload["outcome"], e.payload["code"] ?? null, e.payload["dryRun"] ?? false])).toEqual([
      ["accepted", null, true],
      ["accepted", null, false],
      ["refused", "PLUGIN_NOT_FOUND", false],
      ["data", null, false],
    ]);
    const [dry, commit, refused, empty] = got as [(typeof got)[0], (typeof got)[0], (typeof got)[0], (typeof got)[0]];
    expect(empty.payload["txId"]).toBeUndefined();
    expect(empty.payload["ops"]).toBeUndefined();
    for (const e of [dry, commit]) {
      expect(e.payload["ops"]).toEqual({ "clip.insert": 2 });
      expect(e.payload["args"]).toEqual({ inline: { op: "command", out: txOut(ops) } });
      expect(e.consent.purposes).toContain("training");
    }
    expect(dry.payload["txId"]).toBeUndefined();
    expect(commit.payload["txId"]).toBeDefined();
    expect(JSON.stringify(commit.payload["txId"])).not.toContain(done.txId!);
    expect(refused.payload["args"]).toBeUndefined();
    expect(refused.payload["ops"]).toBeUndefined();
    // The plugin is named by its PluginRef, the command by its keyed hash: no raw id anywhere.
    expect(JSON.stringify(got)).not.toMatch(/@test|probe|nope/);
    expect(refused.payload["command"]).not.toEqual(commit.payload["command"]);
  });

  test("an agent's command commits under the cursor read at invoke (arch D41, #303): its first write seeds the cursor at its own record (#634), a person's command keeps none", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId);
    const root = opened.session.rootBranch!;
    const a = await server.agent(opened.credentialPath);
    const author = `agent:editor:${opened.session.id}`;
    const pin = ok<{ rev: number }>(await a.call("snapshot.get", { projectId, branch: root })).rev;
    expect(server.core.store.cursors.get(author, projectId, root)).toBeUndefined();
    // The payload's `seenRev` is not an agent's to choose: ignored, and the write is blind.
    ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/edit", txOut([insert(5, 5, asset)]), { branch: root, seenRev: pin + 50 }));
    expect(server.core.store.cursors.get(author, projectId, root)?.rev).toBe(pin + 1);
    // A person's command is taken with the `seenRev` it sent, and the agent's cursor stays.
    expect(ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/edit", txOut([insert(10, 5, asset)]), { seenRev: 1 })).outcome).toBe("accepted");
    expect(server.core.store.cursors.ofAuthor(author)).toEqual([expect.objectContaining({ projectId, branch: root, rev: pin + 1 })]);
  });

  test("an agent's dry run is planned and judged by the store through the real handler (#634): a change since its cursor is a conflict with details, nothing committed", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId);
    const root = opened.session.rootBranch!;
    const a = await server.agent(opened.credentialPath);
    const author = `agent:editor:${opened.session.id}`;
    const snap = ok<{ rev: number; generation: { incarnation: string; n: number } }>(await a.call("snapshot.get", { projectId, branch: root }));
    server.core.store.cursors.seed(author, projectId, root, { rev: snap.rev, generation: snap.generation });
    // A person puts a clip where the command will, after the agent's read.
    ok(await commit(local, projectId, { ...tx("01T00000000000000000000003", snap.rev, [insert(5, 2, asset)]), branch: root }));
    const dry = ok<PluginCommandRunResult>(await run(a, projectId, "plugin:@test/probe/edit", txOut([insert(5, 5, asset)]), { branch: root, dryRun: true }));
    expect(dry).toMatchObject({ outcome: "conflict", rev: snap.rev + 1, details: { seen: { seenRev: snap.rev, head: snap.rev + 1 } } });
    const since = (dry.details as { conflicts: Array<{ details: { since: { author: string } } }> }).conflicts[0]!.details.since;
    expect(since.author).toBe("test");
    const headOf = async () => ok<{ branches: Array<{ id: string; head: number }> }>(await local.call("branch.list", { projectId, all: true })).branches.find((b) => b.id === root)!.head;
    expect(await headOf()).toBe(snap.rev + 1);
    expect(server.core.store.cursors.get(author, projectId, root)?.rev).toBe(snap.rev);
    // A dry run that plans clean (a person's, unjudged) is data, and the handler planned it: nothing committed.
    expect(ok<PluginCommandRunResult>(await run(local, projectId, "plugin:@test/probe/edit", txOut([insert(20, 1, asset)]), { branch: root, dryRun: true }))).toMatchObject({ outcome: "data", dryRun: true, rev: snap.rev + 1 });
    expect(await headOf()).toBe(snap.rev + 1);
  });
});
