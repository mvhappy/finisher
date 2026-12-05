// Plugin hook handlers in the hook engine (7F plan Task 10, Decisions 19, 20; replaces the 8B
// plan's Task 17 finisherd half). A real server (`server.ts`'s `serve`: the plugin host, the job
// engine, the chain, the agent runtime), the 8B test probe (`fixtures/plugins/probe`) installed
// by writing its rows into the running server's `control.db`, with a `hooks.json` that says what
// each handler answers and where it logs. Agent sessions run on the scripted `fake` harness
// (`FIN_TEST_HOOKS=1`); command hooks run `direct`.
//
// - A handler receives an event only with a `hooks:observe` grant naming it, checked at every
//   run (grants change without a restart), and only in a project its rights reach.
// - The plugin layer runs last; a handler's identity is `plugin:<id>/<handler>`; a block is
//   `HOOK_BLOCKED` and a `hook.block` row with `layer: plugin` and the plugin's id.
// - No `modify` (Decision 19): a `modify` answer is a failure, with or without `hooks:modify`.
// - The manifest's `timeoutS`, then the handler's `onTimeout`, else the plugin default: every
//   blocking event fails closed (owner, 2026-11-15), so a crafted crash never lets a call through.
// - The job's rights are the event's principal ∩ the plugin's grants.
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import type { HookEvent, JobView, JobViewSchema, Node, Session } from "@finisher/contracts";
import type { HookContribution, HookRequest, Permission, PluginHookRequest } from "@finisher/core-types";
import { jobKindVersions, sandboxStatus, serverIdentity, validateJobParams } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { controlDbPath, openControlStore } from "../src/control/db.ts";
import type { ConfiguredHook } from "../src/hooks/config.ts";
import type { HookAt } from "../src/hooks/engine.ts";
import { jobFailure, makePluginHooks, PLUGIN_HOOK_PAYLOAD_BYTES, UNREADABLE } from "../src/plugins/host/hooks.ts";
import { addLogRoots, scrubLogText } from "../src/plugins/host/log.ts";
import { makePluginHost } from "../src/plugins/host/processes.ts";
import { type PluginRootSource, rootsSignal } from "../src/plugins/host/roots.ts";
import { systemInvoker } from "../src/plugins/host/rights.ts";
import { grantsOf } from "../src/plugins/store-sync.ts";
import { type InstalledFull, PluginTables } from "../src/plugins/tables.ts";
import { CONSOLE } from "../src/principal.ts";
import { AgentServer, code } from "./support/agent-server.ts";
import { addAsset, commit, confirmed, type Exit, generationOf, insert, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const PROBE = join(import.meta.dirname, "fixtures", "plugins", "probe");
const FAKE = join(import.meta.dirname, "fixtures", "hooks", "fake-hook.mjs");
const DIRECT = () => ({ ...sandboxStatus(), hook: { kind: "disabled" as const, reason: "profileNotReady" as const } });
const PLUGIN = "@test/probe";
const name = (handler: string) => `plugin:${PLUGIN}/${handler}`;

const hooksEnv = process.env.FIN_TEST_HOOKS;
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooksEnv === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooksEnv;
});

let tmp: string;
let serverData: string;
let server: AgentServer | undefined;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "plugins-hooks-")));
  serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  copyFileSync(FAKE, join(serverData, "fake-hook.mjs"));
});
afterEach(async () => {
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true, maxRetries: 3 });
});

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
/** A run that goes on until interrupted (the session stays `running`). */
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };

/** A fake command hook in the user layer. */
const userHook = (id: string, event: HookEvent, args: readonly string[], more: Record<string, unknown> = {}) => ({ id, event, run: ["node", "fake-hook.mjs", ...args], file: "fake-hook.mjs", ...more });

const observe = (...hooks: HookEvent[]): Permission => ({ perm: "hooks:observe", hooks });

interface ProbeSpec {
  readonly hooks: readonly HookContribution[];
  readonly grants: readonly Permission[];
  /** What each handler answers (`hooks.json`'s `handlers`). */
  readonly handlers?: Record<string, unknown>;
  /** The probe's `contributes.commands` (titles `cmd.<name>`). */
  readonly commands?: ReadonlyArray<{ readonly name: string; readonly args: unknown; readonly writes?: boolean }>;
}

const storeDir = (plugin = PLUGIN) => join(serverData, "plugins", "store", plugin, "1.0.0-t");


function withTables<A>(f: (t: PluginTables) => A): A {
  const control = openControlStore(serverData, { serverId: serverIdentity(serverData).id, checkpoint: false });
  try {
    return f(new PluginTables(control));
  } finally {
    void control.close();
  }
}

const setGrants = (grants: readonly Permission[], plugin = PLUGIN) => withTables((t) => t.setGrants(plugin, "1.0.0", grants.map((g) => JSON.stringify(g)), "console:console", 0));
const setHandlers = (handlers: Record<string, unknown>, plugin = PLUGIN) => writeFileSync(join(storeDir(plugin), "hooks.json"), JSON.stringify({ handlers }));

/** Installs the probe as `plugin` in the running server's store and control.db, enabled, with `spec`'s hooks and grants. */
function installProbe(spec: ProbeSpec, plugin = PLUGIN): void {
  const full = storeDir(plugin);
  mkdirSync(dirname(full), { recursive: true });
  cpSync(PROBE, full, { recursive: true });
  const manifest = JSON.parse(readFileSync(join(full, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
  const events = [...new Set(spec.hooks.map((h) => h.event))];
  const commands = spec.commands?.map((c) => ({ ...c, title: `cmd.${c.name}` }));
  const messages = commands === undefined ? {} : { messages: "messages", locales: ["en"] };
  writeFileSync(join(full, "finisher-plugin.json"), JSON.stringify({ ...manifest, id: plugin, hostApi: "^1.3", ...messages, permissions: [{ perm: "project:read" }, observe(...events)], contributes: { hooks: spec.hooks, ...(commands === undefined ? {} : { commands }) } }));
  if (commands !== undefined) {
    mkdirSync(join(full, "messages"));
    writeFileSync(join(full, "messages", "en.json"), JSON.stringify(Object.fromEntries(commands.map((c) => [c.title, c.name]))));
  }
  setHandlers(spec.handlers ?? {}, plugin);
  withTables((t) => t.addPlugin({ id: plugin, version: "1.0.0", source: "registry", treeHash: "t", dir: `store/${plugin}/1.0.0-t`, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 }));
  setGrants(spec.grants, plugin);
}

let n = 0;
/** The person's client of the running server (reads generations). */
let srvLocal: NdjsonClient | undefined;
const id = () => `01T${String(++n).padStart(23, "0")}`;

interface Booted {
  readonly local: NdjsonClient;
  readonly projectId: string;
}

/** The whole id of each project's asset (minted ids carry a device tag; a bare `a1` names nothing). */
const assetOf = new Map<string, string>();

/** A server whose user layer holds `userHooks`, the probe installed, a project with an asset on `main`. */
async function boot(probe: ProbeSpec, userHooks: unknown[] = [], plugin = PLUGIN): Promise<Booted> {
  writeFileSync(join(serverData, "settings.json"), JSON.stringify({ hooks: userHooks }));
  server = new AgentServer(serverData, { timers: false, fakeScripts: [WORKING], hooks: { status: DIRECT } });
  await server.start();
  installProbe(probe, plugin);
  const local = await server.local();
  srvLocal = local;
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  assetOf.set(projectId, ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx(id(), 0, [addAsset()]))).bindings["$a"]!);
  return { local, projectId };
}

async function until<A>(f: () => A | undefined | false | Promise<A | undefined | false>, what: string, ms = 10_000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = await f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

const srv = () => server!;
const status = (sessionId: string) => srv().core.store.get(sessionId)!.status;
const nodes = (sessionId: string) => srv().core.store.nodes(sessionId);
const payloadOf = (node: Node) => node.payload as Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
const stats = () => srv().agents.hookWiring.engine.stats().events;
const settled = () => srv().agents.hookWiring.engine.settled();
const hookNotices = (sessionId: string) => nodes(sessionId).filter((x) => x.kind === "notice" && payloadOf(x).hook !== undefined).map((x) => payloadOf(x).hook as Record<string, unknown>);

/** A session `local` started on the fake harness, in its first run; its credential's client. */
async function started(b: Booted, mode?: "plan") {
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await b.local.call("agent.session.start", { projectId: b.projectId, harness: "fake", prompt: "go", ...(mode === undefined ? {} : { mode }) }));
  await until(() => status(session.id) === "running", `${session.id} running`);
  return { session, a: await srv().agent(credentialPath(srv().core.store.root, session.id)) };
}

const branches = async (c: NdjsonClient, projectId: string) => ok<{ branches: Array<{ id: string; name?: string; head: number }> }>(await c.call("branch.list", { projectId, all: true })).branches;
const head = async (c: NdjsonClient, projectId: string, branch: string) => (await branches(c, projectId)).find((x) => x.id === branch || x.name === branch)!.head;
/** A clip on `on`, as `c`: one `tx.commit` (its history generation read as the person, so the call is the agent's only one). */
const edit = async (c: NdjsonClient, projectId: string, on: string, at = 0) => {
  const generation = await generationOf(srvLocal!, projectId, on);
  // At the head, as `fin` plans a write (an agent's older base is refused, arch D41).
  return c.call("tx.commit", { projectId, tx: { ...tx(id(), await head(srvLocal!, projectId, on), [insert(at, 1, assetOf.get(projectId))]), branch: on }, generation });
};
const details = (e: Exit) => (e.ok ? undefined : (e.error.details as Record<string, unknown>));
/** Jobs as `jobs.list` sends them: a job's project is `projectId` (#571). */
const hookJobs = async (b: Booted) => ok<{ jobs: Array<typeof JobViewSchema.Encoded> }>(await b.local.call("jobs.list", { kind: "plugin.hook" })).jobs.sort((x, y) => (x.id < y.id ? -1 : 1));
/** What the probe's handlers received (their `plugin.hook` jobs' params), in order. */
const received = async (b: Booted): Promise<Array<{ handler: string; event: HookEvent; request: PluginHookRequest & { payload: Record<string, any> } }>> => // eslint-disable-line @typescript-eslint/no-explicit-any
  (await hookJobs(b)).map((j) => {
    const p = j.params as { handler: string; request: PluginHookRequest & { payload: Record<string, any> } }; // eslint-disable-line @typescript-eslint/no-explicit-any
    return { handler: p.handler, event: p.request.event, request: p.request };
  });

/** Audit rows of `kind`: their principal and details. */
function auditRows(kind: string): Array<{ principalKind: string; principalId: string; details: Record<string, unknown> }> {
  const db = new DatabaseSync(controlDbPath(serverData));
  try {
    const rows = db.prepare("SELECT principalKind, principalId, details FROM audit WHERE kind = ? ORDER BY id").all(kind) as Array<{ principalKind: string; principalId: string; details: string }>;
    return rows.map((r) => ({ ...r, details: JSON.parse(r.details) as Record<string, unknown> }));
  } finally {
    db.close();
  }
}

/** A person's merge of a fresh feature branch into `main`. */
async function merge(b: Booted): Promise<Exit> {
  const feat = ok<{ branchInfo: { id: string } }>(await b.local.call("branch.create", { projectId: b.projectId, txId: id(), author: "x", from: "main", name: `feat-${id()}` })).branchInfo.id;
  ok(await edit(b.local, b.projectId, feat));
  return b.local.call("history.merge", { projectId: b.projectId, txId: id(), author: "x", from: feat, into: "main" });
}

describe("receiving events (Decision 20)", () => {
  test("observe_without_grant_receives_nothing: a handler whose hooks:observe is not granted gets no job", async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [{ perm: "project:read" }], handlers: { guard: { reply: { reply: "block", reason: "never" } } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    ok(await edit(a, b.projectId, root));
    expect(await head(b.local, b.projectId, root)).toBe(before + 1);
    expect(await received(b)).toEqual([]);
    expect(await hookJobs(b)).toEqual([]);
    expect(stats().PreCommand).toMatchObject({ runs: 0, blocks: 0, failures: 0 });
  });

  test("observe_grant_is_per_event: only the granted events reach their handlers; a grant change applies at the next event", async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "cmd" }, { event: "PostCommand", handler: "after" }], grants: [observe("PreCommand")] });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    ok(await edit(a, b.projectId, root));
    await settled();
    expect((await received(b)).map((r) => [r.handler, r.event])).toEqual([["cmd", "PreCommand"]]);
    // The request is the event's: its session, its project, the call's command names.
    const [req] = await received(b);
    expect(req!.request).toMatchObject({ event: "PreCommand", v: 1, session: { id: session.id }, project: { id: b.projectId } });
    expect(req!.request.payload.commands).toContain("rpc:tx.commit");
    // Granted now: the next event reaches both, without a restart.
    setGrants([observe("PreCommand", "PostCommand")]);
    ok(await edit(a, b.projectId, root, 5));
    await settled();
    await until(async () => (await received(b)).length === 3, "the PostCommand handler");
    expect((await received(b)).slice(1).map((r) => [r.handler, r.event])).toEqual([["cmd", "PreCommand"], ["after", "PostCommand"]]);
    // And taken away again: nothing more.
    setGrants([]);
    ok(await edit(a, b.projectId, root, 10));
    await settled();
    expect(await received(b)).toHaveLength(3);
  });

  test("plugin_block_refuses_pre_command: HOOK_BLOCKED as plugin:<id>/<handler>, nothing written, audited with the plugin's id", async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [observe("PreCommand")], handlers: { guard: { reply: { reply: "block", reason: "no edits from agents" } } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    const e = await edit(a, b.projectId, root);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name("guard"), reason: "no edits from agents", event: "PreCommand", layer: "plugin" });
    expect(await head(b.local, b.projectId, root)).toBe(before);
    expect(auditRows("hook.block")).toEqual([
      { principalKind: "agent", principalId: session.id, details: { event: "PreCommand", hookId: "guard", layer: "plugin", pluginId: PLUGIN, projectId: b.projectId, session: session.id } },
    ]);
    expect(stats().PreCommand).toMatchObject({ runs: 1, blocks: 1 });
    // A person's call is not an agent's: plugin handlers see agents' commands only.
    ok(await edit(b.local, b.projectId, "main"));
    expect(await received(b)).toHaveLength(1);
  });

  test("plugin_layer_runs_last: a user-layer block stops the chain before any plugin job; contexts join user then plugin", async () => {
    const b = await boot(
      { hooks: [{ event: "PreCommand", handler: "note" }], grants: [observe("PreCommand")], handlers: { note: { reply: { reply: "context", text: "from the plugin" } } } },
      [userHook("no-checkpoint", "PreCommand", ["--reply", "block:not now"], { match: "checkpoint" }), userHook("hint", "PreCommand", ["--reply", "context:from the user"], { match: "clip.insert" })],
    );
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const e = await a.call("history.checkpoint", { projectId: b.projectId, branch: root, name: "c1", txId: id(), author: "x" });
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: "no-checkpoint", layer: "user" });
    expect(await received(b)).toEqual([]);
    expect(await hookJobs(b)).toEqual([]);
    // A commit: the user's context, then the plugin's.
    ok(await edit(a, b.projectId, root));
    const steered = await until(() => nodes(session.id).find((x) => x.kind === "userMessage" && payloadOf(x).trigger === "hook"), "the steer");
    expect(payloadOf(steered)).toMatchObject({ hookContext: { event: "PreCommand", hooks: ["hint", name("note")] } });
    const text = String(payloadOf(steered).text);
    expect(text.indexOf("from the user")).toBeLessThan(text.indexOf("from the plugin"));
    expect(text.indexOf("from the user")).toBeGreaterThanOrEqual(0);
  });

  test("plugin_order_is_plugin_id_then_manifest_order: two plugins, a block stops every later handler", async () => {
    const ctx = (text: string) => ({ reply: { reply: "context", text } });
    // `@test/zeta` is installed first, `@test/alpha` second; each lists its handlers out of alphabetical order.
    const b = await boot({
      hooks: [{ event: "PreCommand", handler: "y-first" }, { event: "PreCommand", handler: "a-block" }, { event: "PreCommand", handler: "c-after" }],
      grants: [observe("PreCommand")],
      handlers: { "y-first": ctx("zeta y"), "a-block": { reply: { reply: "block", reason: "zeta says no" } }, "c-after": ctx("zeta c") },
    }, [], "@test/zeta");
    installProbe({ hooks: [{ event: "PreCommand", handler: "m-first" }, { event: "PreCommand", handler: "b-second" }], grants: [observe("PreCommand")], handlers: { "m-first": ctx("alpha m"), "b-second": ctx("alpha b") } }, "@test/alpha");
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const e = await edit(a, b.projectId, root);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: "plugin:@test/zeta/a-block", layer: "plugin" });
    const ran = async () => (await hookJobs(b)).map((j) => `${(j.via as { plugin: string }).plugin.split("@1")[0]}/${(j.params as { handler: string }).handler}`);
    // By plugin id, then manifest order; nothing after the block is submitted.
    expect(await ran()).toEqual(["@test/alpha/m-first", "@test/alpha/b-second", "@test/zeta/y-first", "@test/zeta/a-block"]);
    // Allowed now: every context, in the same order.
    setHandlers({ "y-first": ctx("zeta y"), "a-block": ctx("zeta a"), "c-after": ctx("zeta c") }, "@test/zeta");
    ok(await edit(a, b.projectId, root));
    expect((await ran()).slice(4)).toEqual(["@test/alpha/m-first", "@test/alpha/b-second", "@test/zeta/y-first", "@test/zeta/a-block", "@test/zeta/c-after"]);
    const steered = await until(() => nodes(session.id).find((x) => x.kind === "userMessage" && payloadOf(x).trigger === "hook"), "the steer");
    const names = ["plugin:@test/alpha/m-first", "plugin:@test/alpha/b-second", "plugin:@test/zeta/y-first", "plugin:@test/zeta/a-block", "plugin:@test/zeta/c-after"];
    expect(payloadOf(steered)).toMatchObject({ hookContext: { event: "PreCommand", hooks: names } });
    const text = String(payloadOf(steered).text);
    const at = ["alpha m", "alpha b", "zeta y", "zeta a", "zeta c"].map((t) => text.indexOf(t));
    expect(at.every((x) => x >= 0)).toBe(true);
    expect([...at].sort((x, y) => x - y)).toEqual(at);
  });

  test("disabled_plugin_hooks_stop_at_once: disabling the plugin stops its handlers at the next event", async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [observe("PreCommand")], handlers: { guard: { reply: { reply: "block", reason: "frozen" } } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    expect(code(await edit(a, b.projectId, root))).toBe("HOOK_BLOCKED");
    const listed = ok<{ hooks: Array<{ layer: string; plugin?: string; id: string }> }>(await (await srv().console()).call("agent.hooks.list", { projectId: b.projectId })).hooks;
    expect(listed.filter((h) => h.layer === "plugin")).toMatchObject([{ id: "guard", plugin: PLUGIN }]);
    withTables((t) => t.setState(PLUGIN, false, "disabled", Date.now()));
    ok(await edit(a, b.projectId, root));
    expect(await received(b)).toHaveLength(1);
    const after = ok<{ hooks: Array<{ layer: string }> }>(await (await srv().console()).call("agent.hooks.list", { projectId: b.projectId })).hooks;
    expect(after.filter((h) => h.layer === "plugin")).toEqual([]);
  });
});

describe("no modify (Decision 19)", () => {
  test("oversized_reply_is_too_large: a reply over 64 KiB as sent fails before control characters are stripped; PreCommand and PreMerge block", { timeout: 30_000 }, async () => {
    // 72 KB of JSON (`\u0000` is six bytes escaped) whose reason is four bytes once stripped.
    const big = { reply: { reply: "block", reason: `${"\u0000".repeat(12_000)}stop` } };
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "loud" }, { event: "PreMerge", handler: "loud-merge" }], grants: [observe("PreCommand", "PreMerge")], handlers: { loud: big, "loud-merge": big } });
    expect(Buffer.byteLength(JSON.stringify(big.reply))).toBeGreaterThan(65_536);
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    const blocked = await edit(a, b.projectId, root);
    expect(code(blocked)).toBe("HOOK_BLOCKED");
    expect(details(blocked)).toMatchObject({ hook: name("loud"), reason: "failed", plugin: PLUGIN, handler: "loud", failure: "tooLarge" });
    expect(blocked.ok ? "" : blocked.error.message).toContain("gave a reply over 64 KiB");
    expect(await head(b.local, b.projectId, root)).toBe(before);
    await until(() => hookNotices(session.id).find((h) => h.failed !== undefined), "the failed notice");
    expect(hookNotices(session.id)).toContainEqual(expect.objectContaining({ event: "PreCommand", id: name("loud"), failed: "tooLarge" }));
    const e = await merge(b);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name("loud-merge"), reason: "failed" });
    expect(stats().PreMerge).toMatchObject({ failures: 1 });
  });

  test("modify_reply_is_a_failure: a modify answer fails; an advisory PreCommand handler passes with a failed notice, PreMerge blocks", { timeout: 30_000 }, async () => {
    const modify = { reply: { reply: "modify", payload: { rewritten: true } } };
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "rewrite", onTimeout: "allow" }, { event: "PreMerge", handler: "gate" }], grants: [observe("PreCommand", "PreMerge")], handlers: { rewrite: modify, gate: modify } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    ok(await edit(a, b.projectId, root));
    expect(await head(b.local, b.projectId, root)).toBe(before + 1);
    await until(() => hookNotices(session.id).find((h) => h.failed !== undefined), "the failed notice");
    expect(hookNotices(session.id)).toContainEqual(expect.objectContaining({ event: "PreCommand", id: name("rewrite"), layer: "plugin", failed: "invalid" }));
    expect(stats().PreCommand).toMatchObject({ runs: 1, failures: 1, blocks: 0 });
    // PreMerge fails closed (a plugin's blocking handler, owner 2026-11-15).
    const e = await merge(b);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name("gate"), reason: "failed", event: "PreMerge", layer: "plugin" });
  });

  test("hooks_modify_grants_nothing: with hooks:modify granted a modify answer is still a failure; no rewrite, no hook.modify row", async () => {
    const b = await boot({
      // Advisory, so the call lands and shows it was not rewritten.
      hooks: [{ event: "PreCommand", handler: "rewrite", onTimeout: "allow" }],
      grants: [observe("PreCommand"), { perm: "hooks:modify", hooks: ["PreCommand"] }],
      handlers: { rewrite: { reply: { reply: "modify", payload: { projectId: "elsewhere" } } } },
    });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    ok(await edit(a, b.projectId, root));
    expect(await head(b.local, b.projectId, root)).toBe(before + 1);
    expect(stats().PreCommand).toMatchObject({ failures: 1 });
    expect(auditRows("hook.modify")).toEqual([]);
    expect(auditRows("hook.block")).toEqual([]);
  });
});

describe("timeouts and rights", () => {
  test("hook_timeout_ordering: the manifest's timeoutS, then the plugin default: PreCommand and PreMerge block", { timeout: 40_000 }, async () => {
    const b = await boot({
      hooks: [{ event: "PreCommand", handler: "slow", timeoutS: 1 }, { event: "PreMerge", handler: "slow-merge", timeoutS: 1 }],
      grants: [observe("PreCommand", "PreMerge")],
      handlers: { slow: { sleepMs: 4000 }, "slow-merge": { sleepMs: 4000 } },
    });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const t0 = Date.now();
    const cut = await edit(a, b.projectId, root);
    // Cut at the manifest's 1 s, not the 10 s default nor the kind's 60 s; and blocked. The details below prove
    // a cut before the 4 s handler answered (under either default it would answer and not block); the clock rules
    // out the 10 s default's cut, with room for a loaded host (3.6 s was seen against the former 3.5 s bound).
    expect(Date.now() - t0).toBeLessThan(8000);
    expect(details(cut)).toMatchObject({ hook: name("slow"), reason: "timeout", plugin: PLUGIN, handler: "slow", failure: "timeout", timeoutS: 1 });
    expect(cut.ok ? "" : cut.error.message).toContain("did not answer within 1 s");
    await until(() => hookNotices(session.id).find((h) => h.code === "HOOK_TIMEOUT"), "the timeout notice");
    expect(hookNotices(session.id)).toContainEqual(expect.objectContaining({ event: "PreCommand", id: name("slow"), layer: "plugin", code: "HOOK_TIMEOUT", timeoutS: 1 }));
    expect(stats().PreCommand.timeouts).toBe(1);
    const e = await merge(b);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name("slow-merge"), reason: "timeout" });
    expect(stats().PreMerge.timeouts).toBe(1);
    // The timed-out jobs were cancelled, not left running.
    await until(async () => (await hookJobs(b)).every((j) => j.state !== "running" && j.state !== "queued"), "the jobs ended");
  });

  test("plugin_rights_are_invoker_and_grants: a session's event runs as the session ∩ the grants; no JobDone; no project reads", async () => {
    const b = await boot(
      { hooks: [{ event: "PreCommand", handler: "look" }], grants: [{ perm: "project:read" }, observe("PreCommand")], handlers: { look: { calls: [{ method: "project.snapshot" }] } } },
      [userHook("jd", "JobDone", ["--append", join(tmp, "jd.log")])],
    );
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    ok(await edit(a, b.projectId, root));
    const [job] = await until(async () => {
      const js = await hookJobs(b);
      return js.length === 1 && js[0]!.state === "succeeded" ? js : undefined;
    }, "the hook job");
    expect(job!.owner).toEqual({ kind: "agent", id: session.id });
    expect(job!.via).toEqual({ plugin: `${PLUGIN}@1.0.0` });
    expect(job!.projectId).toBe(b.projectId);
    expect(job!.rights).toMatchObject({ principal: { kind: "agent", id: session.id }, scopes: ["project.read"], projects: [b.projectId], branchReach: { rootBranch: root, subtree: true } });
    expect(job!.rights?.grants).toEqual([{ perm: "project:read" }, observe("PreCommand")]);
    // Host calls of a hook job pin no branch: no project reads (least privilege).
    const steered = await until(() => nodes(session.id).find((x) => x.kind === "userMessage" && payloadOf(x).trigger === "hook"), "the steer");
    expect(String(payloadOf(steered).text)).toContain('"error":"BRANCH_NOT_ALLOWED"');
    // Its end fires no JobDone (recursion guard, Review Focus 4).
    await settled();
    const jd = join(tmp, "jd.log");
    const kinds = existsSync(jd) ? readFileSync(jd, "utf8").split("\n").filter((l) => l !== "").map((l) => (JSON.parse(l) as { payload: { kind: string } }).payload.kind) : [];
    expect(kinds).not.toContain("plugin.hook");
  });

  test("plugin_request_has_no_project_dir: in one chain a command hook reads the folder, the plugin's job and stdin never do (#439)", async () => {
    const log = join(tmp, "cmd.log");
    const folder = join(tmp, "P");
    const b = await boot(
      { hooks: [{ event: "PreCommand", handler: "look" }], grants: [observe("PreCommand")], handlers: { look: { lineHolds: ['"dir":', JSON.stringify(folder).slice(1, -1)] } } },
      [userHook("cmd", "PreCommand", ["--append", log])],
    );
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    ok(await edit(a, b.projectId, root));
    // The command hook (7F) keeps `project.dir`.
    const [line] = readFileSync(log, "utf8").split("\n").filter((l) => l !== "");
    expect((JSON.parse(line!) as HookRequest).project).toEqual({ id: b.projectId, dir: folder });
    // The plugin's job params name the project by id only, with no folder anywhere.
    const [job] = await hookJobs(b);
    expect((job!.params as { request: PluginHookRequest }).request.project).toEqual({ id: b.projectId });
    expect(JSON.stringify(job!.params)).not.toContain('"dir":');
    expect(JSON.stringify(job!.params)).not.toContain(JSON.stringify(folder).slice(1, -1));
    // Nor the `start` line the plugin read on its stdin.
    const steered = await until(() => nodes(session.id).find((x) => x.kind === "userMessage" && payloadOf(x).trigger === "hook"), "the steer");
    expect(String(payloadOf(steered).text)).toContain("[false,false]");
  });

  test("plugin_hook_job_is_not_submittable_by_rpc: jobs.submit of plugin.hook is JOB_KIND_UNKNOWN", async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [observe("PreCommand")] });
    const request: PluginHookRequest = { event: "PreCommand", v: 1, project: { id: b.projectId }, payload: {} };
    expect(code(await b.local.call("jobs.submit", { kind: "plugin.hook", params: { handler: "guard", request }, project: b.projectId }))).toBe("JOB_KIND_UNKNOWN");
    expect(await hookJobs(b)).toEqual([]);
  });
});

describe("reach of an event (the source alone)", () => {
  /** The host's plugin hook source over a fresh control.db, its job engine a recorder. */
  async function source(o: { source?: "registry" | "dev"; prompt?: boolean; roots?: PluginRootSource } = {}) {
    const sd = join(tmp, "unit");
    mkdirSync(sd, { recursive: true, mode: 0o700 });
    const control = openControlStore(sd, { serverId: "sid-test", checkpoint: false });
    const tables = new PluginTables(control);
    const dir = join(sd, "plugins", "store", PLUGIN, "1.0.0-t");
    mkdirSync(dirname(dir), { recursive: true });
    cpSync(PROBE, dir, { recursive: true });
    const manifest = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8")) as Record<string, unknown>;
    const events: HookEvent[] = ["JobDone", "PreCommand", ...(o.prompt === true ? (["UserPrompt"] as const) : [])];
    const hooks = [{ event: "JobDone", handler: "done" }, { event: "PreCommand", handler: "cmd", timeoutS: 7 }, ...(o.prompt === true ? [{ event: "UserPrompt", handler: "prompt" }] : [])];
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify({ ...manifest, hostApi: "^1.2", permissions: [observe(...events)], contributes: { hooks } }));
    tables.addPlugin({ id: PLUGIN, version: "1.0.0", source: o.source ?? "registry", treeHash: "t", dir: o.source === "dev" ? realpathSync(dir) : `store/${PLUGIN}/1.0.0-t`, kind: "code", enabled: true, state: "active", installedBy: "console:console", installedAt: 0 });
    tables.setGrants(PLUGIN, "1.0.0", [JSON.stringify(observe(...events))], "console:console", 0);
    const host = makePluginHost({ serverData: sd, control, tables, ...(o.roots === undefined ? {} : { roots: o.roots }) });
    const submitted: Array<{ owner: unknown; spec: Record<string, unknown> }> = [];
    host.pluginHooks.bind({
      submit: (owner, spec) => Effect.sync(() => (submitted.push({ owner, spec: spec as unknown as Record<string, unknown> }), { id: `j${submitted.length}` }) as unknown as JobView),
      wait: (ids) => Effect.succeed(ids.map((j) => ({ id: j, state: "succeeded", result: { reply: "allow" } }) as unknown as JobView)),
      cancel: () => Effect.die("not cancelled"),
    });
    return { host, tables, submitted, close: async () => (await Effect.runPromise(host.close()), await control.close()) };
  }

  const req = (event: HookEvent, projectId?: string): PluginHookRequest => ({ event, v: 1, ...(projectId === undefined ? {} : { project: { id: projectId } }), payload: {} });
  const row = (event: HookEvent, handler: string): ConfiguredHook => ({ layer: "plugin", source: PLUGIN, id: handler, event, plugin: PLUGIN });

  test("server_scoped_events_reach_only_rights_over_every_project: system yes, a project's agent no; out-of-reach projects no", async () => {
    const s = await source();
    try {
      expect(s.host.pluginHooks.rows()).toEqual([
        { plugin: PLUGIN, event: "JobDone", handler: "done", timeoutS: 10 },
        { plugin: PLUGIN, event: "PreCommand", handler: "cmd", timeoutS: 7 },
      ]);
      const system: HookAt = { principal: systemInvoker("library") };
      expect(await s.host.pluginHooks.run(row("JobDone", "done"), req("JobDone"), system)).toEqual({ reply: "allow" });
      expect(s.submitted).toHaveLength(1);
      expect(s.submitted[0]!.spec).toMatchObject({ kind: "plugin.hook", params: { handler: "done", request: { event: "JobDone" } }, via: { plugin: `${PLUGIN}@1.0.0` }, priority: "interactive", maxAttempts: 1 });
      expect(s.submitted[0]!.spec["project"]).toBeUndefined();
      // An agent reaching one project: a server-scoped event, and another project's, never reach it.
      const agent: HookAt = { principal: { kind: "agent", id: "s1", scopes: ["project.read"], projects: ["p1"] } };
      expect(await s.host.pluginHooks.run(row("JobDone", "done"), req("JobDone"), agent)).toMatchObject({ notRun: "notReceived" });
      expect(await s.host.pluginHooks.run(row("JobDone", "done"), req("JobDone", "p2"), { ...agent, projectId: "p2" })).toMatchObject({ notRun: "notReceived" });
      // A person reaches every project: a server-scoped event reaches it.
      expect(await s.host.pluginHooks.run(row("JobDone", "done"), req("JobDone"), { principal: CONSOLE })).toEqual({ reply: "allow" });
      expect(s.submitted).toHaveLength(2);
      // A handler the manifest does not declare is not run: on a blocking event it was listed
      // under files that changed since, so it fails closed (#192 review); otherwise it lapses.
      expect(await s.host.pluginHooks.run(row("PreCommand", "nope"), req("PreCommand"), system)).toMatchObject({ kind: "unavailable", detail: "the plugin's files changed during this event" });
      expect(await s.host.pluginHooks.run(row("JobDone", "nope"), req("JobDone"), system)).toMatchObject({ notRun: "notReceived" });
      expect(s.submitted).toHaveLength(2);
    } finally {
      await s.close();
    }
  });

  // 8I Task 9 (Decision 7): a signed advisory's disable keeps the guards; only they stand.
  test("observe_handlers_lapse_after_advisory: an advisory-disabled plugin lists its blocking handlers alone; its observe handler lapses, its guard blocks revoked; nothing runs", async () => {
    const s = await source();
    try {
      s.tables.setState(PLUGIN, false, "revoked", 1, "advisory");
      expect(s.host.pluginHooks.rows()).toEqual([{ plugin: PLUGIN, event: "PreCommand", handler: "cmd", timeoutS: 7 }]);
      const system: HookAt = { principal: systemInvoker("library") };
      expect(await s.host.pluginHooks.run(row("JobDone", "done"), req("JobDone"), system)).toMatchObject({ notRun: "notReceived" });
      expect(await s.host.pluginHooks.run(row("PreCommand", "cmd"), req("PreCommand"), system)).toMatchObject({ kind: "unavailable", closed: "revoked", closedBy: "advisory" });
      expect(s.submitted).toHaveLength(0);
      // A person's disable of the revoked row lifts the guard.
      s.tables.setState(PLUGIN, false, "revoked", 2, "person");
      expect(s.host.pluginHooks.rows()).toEqual([]);
      expect(await s.host.pluginHooks.run(row("PreCommand", "cmd"), req("PreCommand"), system)).toMatchObject({ notRun: "notReceived" });
      // `storeMissing` holds nothing (Decision 7): the row is disabled, its guards gone.
      s.tables.setState(PLUGIN, true, "active", 3);
      s.tables.setState(PLUGIN, false, "disabled", 4, "storeMissing");
      expect(s.host.pluginHooks.rows()).toEqual([]);
      expect(s.submitted).toHaveLength(0);
    } finally {
      await s.close();
    }
  });

  test("hook_payload_paths_are_file_names (#511): a plugin handler reads every path string as its file name", async () => {
    const s = await source();
    try {
      const system: HookAt = { principal: systemInvoker("library") };
      const sent = (i: number) => (s.submitted[i]!.spec["params"] as { request: PluginHookRequest & { payload: unknown } }).request.payload;
      // As sent: project.open's folder, a person's asset.add path, a path that leaves the project.
      const payload = {
        rpc: "tx.commit",
        command: "asset.add",
        commands: ["asset.add", "rpc:tx.commit"],
        payload: { projectId: "p1", dir: "/Users/someone/Secret/p", tx: { ops: [{ op: "asset.add", path: "C:\\Secret\\a.mov" }, { op: "asset.add", path: "../Secret/b.mov" }, { op: "asset.add", path: "media/c.mov" }] } },
      };
      const event = { ...req("PreCommand"), payload };
      expect(await s.host.pluginHooks.run(row("PreCommand", "cmd"), event, system)).toEqual({ reply: "allow" });
      expect(sent(0)).toEqual({ ...payload, payload: { projectId: "p1", dir: "p", tx: { ops: [{ op: "asset.add", path: "a.mov" }, { op: "asset.add", path: "b.mov" }, { op: "asset.add", path: "media/c.mov" }] } } });
      expect(JSON.stringify(s.submitted)).not.toContain("Secret");
      // The size cap counts what the plugin receives: over it only before redaction, it is sent.
      const long = { path: `/${"x".repeat(PLUGIN_HOOK_PAYLOAD_BYTES)}/clip.mov` };
      expect(await s.host.pluginHooks.run(row("PreCommand", "cmd"), { ...req("PreCommand"), payload: long }, system)).toEqual({ reply: "allow" });
      expect(sent(1)).toEqual({ path: "clip.mov" });
      // A lone surrogate (a cut emoji) is sent as U+FFFD, not refused.
      expect(await s.host.pluginHooks.run(row("PreCommand", "cmd"), { ...req("PreCommand"), payload: { text: "a\ud800" } }, system)).toEqual({ reply: "allow" });
      expect(sent(2)).toEqual({ text: "a\ufffd" });
      // Null, a primitive and no payload at all.
      for (const payload of [null, "/Secret/x.mov", "plain"]) await s.host.pluginHooks.run(row("PreCommand", "cmd"), { ...req("PreCommand"), payload }, system);
      expect([3, 4, 5].map(sent)).toEqual([null, "x.mov", "plain"]);
      const { payload: _none, ...bare } = req("PreCommand");
      await s.host.pluginHooks.run(row("PreCommand", "cmd"), bare as PluginHookRequest, system);
      expect(sent(6)).toBeUndefined();
      // A payload that cannot be redacted (a BigInt has no JSON) is never sent: the handler fails.
      const bad = await s.host.pluginHooks.run(row("PreCommand", "cmd"), { ...req("PreCommand"), payload: { n: 1n } }, system);
      expect(bad).toMatchObject({ kind: "unavailable", detail: expect.stringMatching(/^payload/) });
      expect(s.submitted).toHaveLength(7);
    } finally {
      await s.close();
    }
  });

  test("hook_payload_text_paths_are_file_names (#545): a UserPrompt's text reaches the plugin with each path inside it its file name", async () => {
    const s = await source({ prompt: true });
    // A server-data folder with spaces: a known root matches whole.
    const removeRoots = addLogRoots(["/Volumes/Fin Disk/server data"]);
    try {
      const system: HookAt = { principal: systemInvoker("library") };
      const sent = (i: number) => (s.submitted[i]!.spec["params"] as { request: PluginHookRequest & { payload: unknown } }).request.payload;
      const text = `import ${join(homedir(), "Movies", "a.mov")} and /Volumes/Fin Disk/server data/b.mov, then /opt/media/c.mov; keep /cut and/or 16:9 https://example.org/a/b`;
      const payload = { text, origin: "console" };
      expect(await s.host.pluginHooks.run(row("UserPrompt", "prompt"), { ...req("UserPrompt"), payload }, system)).toEqual({ reply: "allow" });
      expect(sent(0)).toEqual({ text: "import a.mov and b.mov, then c.mov; keep /cut and/or 16:9 https://example.org/a/b", origin: "console" });
      expect(JSON.stringify(s.submitted)).not.toContain(homedir());
      // The memo follows the roots: once the folder is no root, the same payload is redacted again (by shape only, so the space ends its path).
      removeRoots();
      await s.host.pluginHooks.run(row("UserPrompt", "prompt"), { ...req("UserPrompt"), payload }, system);
      expect((sent(1) as { text: string }).text).toBe("import a.mov and Fin Disk/server data/b.mov, then c.mov; keep /cut and/or 16:9 https://example.org/a/b");
    } finally {
      removeRoots();
      await s.close();
    }
  });

  test("hook_payload_server_roots_go_whole (#697): the project's, a library's and a linked folder's paths, spaces and all, reach the plugin as file names", async () => {
    // Folders with spaces nowhere under the host's: only the server's roots take them out whole.
    const project = "/Volumes/My Projects/Trip 2024";
    const library = "/Volumes/Stock Disk/Footage 2023";
    const folder = "/Volumes/Link Disk/Shared Clips";
    const libraries: string[] = [];
    const changed = rootsSignal();
    const roots: PluginRootSource = { dirOf: (id) => (id === "p1" ? project : undefined), serverDirs: () => [...libraries, folder], onChange: changed.subscribe };
    const s = await source({ prompt: true, roots });
    try {
      const at: HookAt = { projectId: "p1", principal: systemInvoker("library") };
      const sent = (i: number) => ((s.submitted[i]!.spec["params"] as { request: PluginHookRequest & { payload: unknown } }).request.payload as { text: string }).text;
      const text = `import ${project}/a.mov, ${library}/b.mov and ${folder}/c.mov`;
      const payload = { text, origin: "console" };
      const run = () => s.host.pluginHooks.run(row("UserPrompt", "prompt"), { ...req("UserPrompt", "p1"), payload }, at);
      expect(await run()).toEqual({ reply: "allow" });
      // The library is not mapped yet: the shape scan alone keeps the tail after its space.
      expect(sent(0)).toBe("import a.mov, Stock Disk/Footage 2023/b.mov and c.mov");
      // Mapped while the server runs (the registry tells of it): the same payload is redacted again under the new roots.
      libraries.push(library);
      changed.bump();
      await run();
      expect(sent(1)).toBe("import a.mov, b.mov and c.mov");
      for (const part of ["My Projects", "Trip 2024", "Footage 2023", "Shared Clips"]) expect(JSON.stringify(s.submitted[1])).not.toContain(part);
      // The server log loses them whole too (the open projects' folders come the same way: `serverRootDirs`).
      expect(scrubLogText(`open ${library}/b.mov and ${folder}/c.mov`)).toBe("open <path> and <path>");
      // A server-scoped event (no project) still loses the server's roots.
      await s.host.pluginHooks.run(row("UserPrompt", "prompt"), { ...req("UserPrompt"), payload: { text: `see ${folder}/c.mov` } }, { principal: systemInvoker("library") });
      expect(sent(2)).toBe("see c.mov");
    } finally {
      await s.close();
    }
    // A closed host's roots go with it.
    expect(scrubLogText(`open ${folder}/c.mov`)).not.toBe("open <path>");
  });

  test("plugin_hook_params_are_rust_typed: fin-node validates plugin.hook v1 params as HookRun", () => {
    expect(jobKindVersions()).toContainEqual({ kind: "plugin.hook", version: 1 });
    const request: PluginHookRequest = { event: "JobDone", v: 1, payload: {} };
    expect(validateJobParams("plugin.hook", 1, { handler: "done", request })).toMatchObject({ ok: true });
    expect(validateJobParams("plugin.hook", 1, { handler: "done", request: { ...request, event: "PreOp" } })).toMatchObject({ ok: false });
  });

  test("dev_plugin_handlers_never_see_agent_events: a developer plugin's handler gets people's and the system's events only", async () => {
    const s = await source({ source: "dev" });
    try {
      const agent: HookAt = { projectId: "p1", principal: { kind: "agent", id: "s1", scopes: ["project.read"], projects: ["p1"] } };
      expect(await s.host.pluginHooks.run(row("PreCommand", "cmd"), req("PreCommand", "p1"), agent)).toMatchObject({ notRun: "notReceived" });
      expect(await s.host.pluginHooks.run(row("JobDone", "done"), req("JobDone", "p1"), { projectId: "p1", principal: CONSOLE })).toEqual({ reply: "allow" });
      expect(s.submitted).toHaveLength(1);
    } finally {
      await s.close();
    }
  });
});

// A crash loop never lifts a guard (security review 2026-11-15, bug 2): an agent that crashes a
// plugin on purpose (three `PLUGIN_CRASHED` job ends in ten minutes, through the plugin's own
// commands) must not thereby switch the plugin's blocking hooks off. While the plugin is enabled
// but not active (`crashLoop`, `revoked`), each of its blocking handlers that would receive the
// event stands as a synthetic blocker (as `<layer>.unreadable` does, Decision 8): `HOOK_BLOCKED
// {reason: <state>}` naming the plugin, with the fix. Observe-only handlers lapse. Only a person's
// disable or removal lifts them. An agent's crashes in a project loop that project alone (8J
// Task 1): the row stays `active`, and the block names the project.
describe("a plugin that is not active keeps its blocking hooks (fail closed)", () => {
  const CRASH = { type: "object", properties: { op: { type: "string", enum: ["crash"] } }, required: ["op"], additionalProperties: false };
  const spec: ProbeSpec = {
    hooks: [
      { event: "PreMerge", handler: "gate" },
      { event: "PreCommand", handler: "guard" },
      { event: "SessionEnd", handler: "seen" },
    ],
    grants: [observe("PreMerge", "PreCommand", "SessionEnd")],
    handlers: {},
    commands: [{ name: "boom", args: CRASH }],
  };
  const state = () => withTables((t) => t.installedOne(PLUGIN)?.state);
  const projectLooped = (projectId: string) => withTables((t) => t.crashLoops.looped(PLUGIN, projectId));
  const pluginRows = async (b: Booted) => ok<{ hooks: Array<{ layer: string; id: string; event: string }> }>(await (await srv().console()).call("agent.hooks.list", { projectId: b.projectId })).hooks.filter((h) => h.layer === "plugin");

  test("agent_driven_crash_loop_keeps_guards: crashing the plugin through its own commands blocks merges and commands until a person disables it", { timeout: 60_000 }, async () => {
    const b = await boot(spec);
    ok(await merge(b));
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    ok(await edit(a, b.projectId, root));
    // The agent crashes the plugin three times with crafted arguments.
    for (let i = 0; i < 3; i++) {
      const crashed = await a.call("plugin.command.run", { projectId: b.projectId, name: `plugin:${PLUGIN}/boom`, args: { op: "crash" }, branch: root });
      expect(code(crashed)).toBe("PLUGIN_CRASHED");
    }
    await until(() => projectLooped(b.projectId), "the crash loop");
    expect(state()).toBe("active");
    const jobs = (await hookJobs(b)).length;

    // The person's merge: the guard still stands, failing closed, and says why and what to do.
    const e = await merge(b);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name("gate"), reason: "crashLoop", event: "PreMerge", layer: "plugin", plugin: PLUGIN, pluginState: "crashLoop", projectId: b.projectId });
    expect(e.ok ? "" : e.error.fix).toContain(`finisherd plugin enable ${PLUGIN} --project ${b.projectId}`);
    expect(e.ok ? "" : e.error.message).toContain(PLUGIN);
    // The agent's commands too; no handler job runs for either (the plugin is not running).
    expect(details(await edit(a, b.projectId, root))).toMatchObject({ hook: name("guard"), reason: "crashLoop" });
    expect((await hookJobs(b)).length).toBe(jobs);
    // Listed as an active plugin's (other projects run them); in this project the observe-only one lapses at its run.
    expect((await pluginRows(b)).map((h) => [h.id, h.event])).toEqual([["gate", "PreMerge"], ["guard", "PreCommand"], ["seen", "SessionEnd"]]);
    expect(auditRows("hook.block").at(-1)).toMatchObject({ details: { event: "PreCommand", hookId: "guard", layer: "plugin", pluginId: PLUGIN } });

    // Only a person's disable lifts them.
    ok(await confirmed(await srv().console(), "plugin.disable", { id: PLUGIN }));
    ok(await merge(b));
    ok(await edit(a, b.projectId, root));
    expect(await pluginRows(b)).toEqual([]);
  });

  test("revoked_plugin_keeps_guards: a revocation fails its blocking hooks closed; a person's disable lifts them", { timeout: 30_000 }, async () => {
    const b = await boot(spec);
    ok(await merge(b));
    // A bundled-style revocation keeps the owner's `enabled`.
    withTables((t) => t.setState(PLUGIN, true, "revoked", Date.now()));
    const e = await merge(b);
    expect(details(e)).toMatchObject({ hook: name("gate"), reason: "revoked", pluginState: "revoked" });
    withTables((t) => t.setState(PLUGIN, false, "revoked", Date.now()));
    ok(await merge(b));
  });

  // 8I Task 9 (Decision 7, fc §4.6 part 3): a host-made disable keeps the guards failing closed
  // until a person acknowledges it; a person's own disable lifts them.
  test("advisory_disable_keeps_guard_failing_closed: a signed advisory's disable blocks merges and commands with reason revoked, disabledBy advisory", { timeout: 30_000 }, async () => {
    const b = await boot(spec);
    ok(await merge(b));
    const jobs = (await hookJobs(b)).length;
    withTables((t) => t.setState(PLUGIN, false, "revoked", Date.now(), "advisory"));
    const e = await merge(b);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name("gate"), reason: "revoked", event: "PreMerge", layer: "plugin", plugin: PLUGIN, pluginState: "revoked", disabledBy: "advisory" });
    expect(e.ok ? "" : e.error.message).toContain("signed advisory");
    expect(e.ok ? "" : e.error.fix).toBe(
      `a signed advisory revoked the plugin ${PLUGIN} and disabled it, and its blocking hooks fail closed until a person acknowledges it: disable it yourself (finisherd plugin disable ${PLUGIN}), or update it to a version the advisory does not name (finisherd plugin update ${PLUGIN})`,
    );
    // Nothing of the plugin runs; only its blocking handlers are listed.
    expect((await hookJobs(b)).length).toBe(jobs);
    expect((await pluginRows(b)).map((h) => h.id)).toEqual(["gate", "guard"]);
  });

  test("person_disable_lifts_guard: a person's disable of an advisory-revoked plugin records person and lifts its guards", { timeout: 30_000 }, async () => {
    const b = await boot(spec);
    withTables((t) => t.setState(PLUGIN, false, "revoked", Date.now(), "advisory"));
    expect(code(await merge(b))).toBe("HOOK_BLOCKED");
    ok(await confirmed(await srv().console(), "plugin.disable", { id: PLUGIN }));
    expect(withTables((t) => t.installedOne(PLUGIN))).toMatchObject({ enabled: false, state: "revoked", disabledBy: "person" });
    ok(await merge(b));
    expect(await pluginRows(b)).toEqual([]);
  });

  test("unreadable_manifest_keeps_guards: an enabled plugin whose manifest cannot be read blocks its granted blocking events until it reads again", { timeout: 30_000 }, async () => {
    const b = await boot(spec);
    const BROKEN = "@test/broken";
    const { commands: _commands, ...hooksOnly } = spec;
    installProbe(hooksOnly, BROKEN);
    const manifest = join(storeDir(BROKEN), "finisher-plugin.json");
    const good = readFileSync(manifest, "utf8");
    writeFileSync(manifest, "{ not json");
    const e = await merge(b);
    expect(details(e)).toMatchObject({ hook: `plugin:${BROKEN}/.manifest`, reason: "unreadable", event: "PreMerge", layer: "plugin", plugin: BROKEN, pluginState: "unreadable" });
    writeFileSync(manifest, good);
    ok(await merge(b));
  });

  test("schema_invalid_hooks_keep_guards: a store-edited hooks list that does not decode (a bad onTimeout, an unknown event) blocks as an unreadable manifest", { timeout: 30_000 }, async () => {
    const b = await boot(spec);
    const { commands: _commands, ...hooksOnly } = spec;
    // A version's manifest is read once (`plugins/host/hooks.ts`): one plugin per broken list.
    for (const [i, bad] of [{ event: "PreMerge", handler: "gate", onTimeout: "sometimes" }, { event: "PreOp", handler: "gate" }].entries()) {
      const BROKEN = `@test/broken-${i}`;
      installProbe(hooksOnly, BROKEN);
      const manifest = join(storeDir(BROKEN), "finisher-plugin.json");
      const good = readFileSync(manifest, "utf8");
      const parsed = JSON.parse(good) as { contributes: { hooks: unknown[] } };
      // Every guard of the list, the valid ones too, would otherwise be dropped silently.
      writeFileSync(manifest, JSON.stringify({ ...parsed, contributes: { hooks: [...parsed.contributes.hooks, bad] } }));
      const e = await merge(b);
      expect(details(e), JSON.stringify(bad)).toMatchObject({ hook: `plugin:${BROKEN}/.manifest`, reason: "unreadable", event: "PreMerge", layer: "plugin", plugin: BROKEN, pluginState: "unreadable" });
      writeFileSync(manifest, good);
      ok(await merge(b));
    }
  });

  // Owner decision OD2 (2026-11-17; 7F plan Task 15): deleting a plugin's store folder must not
  // lift its guards. The start keeps such a plugin enabled (`store-sync.ts`, plugins-review); here
  // the folder goes while the server runs, which reaches the same state at the next dispatch.
  test("store_missing_guard_plugin_stays_enabled_and_blocks (#192): its granted blocking events block with plugin files missing: reinstall; observe handlers lapse; a restored folder or a person's disable lifts it", { timeout: 60_000 }, async () => {
    const b = await boot(spec);
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    // Before any handler ran: no process is warm from the folder that goes (a reinstall stops those, plugins-review).
    const away = join(tmp, "probe-away");
    cpSync(storeDir(), away, { recursive: true });
    rmSync(storeDir(), { recursive: true });
    const jobs = (await hookJobs(b)).length;

    const e = await merge(b);
    expect(code(e)).toBe("HOOK_BLOCKED");
    expect(details(e)).toMatchObject({ hook: name(".manifest"), reason: "storeMissing", event: "PreMerge", layer: "plugin", plugin: PLUGIN, pluginState: "storeMissing" });
    expect(e.ok ? "" : e.error.message).toContain("plugin files missing: reinstall");
    expect(e.ok ? "" : e.error.fix).toContain(`finisherd plugin install ${PLUGIN}@1.0.0`);
    expect(e.ok ? "" : e.error.fix).toContain(`finisherd plugin disable ${PLUGIN}`);
    expect(details(await edit(a, b.projectId, root))).toMatchObject({ hook: name(".manifest"), reason: "storeMissing", event: "PreCommand" });
    // Nothing ran, and the observe-only handler lapsed: only the synthetic blockers are listed.
    expect((await hookJobs(b)).length).toBe(jobs);
    expect((await pluginRows(b)).every((h) => h.id === ".manifest")).toBe(true);
    // Audited with its details (the stand-in's id is a `hook.block` id, #192 review).
    expect(auditRows("hook.block").at(-1)).toMatchObject({ details: { event: "PreCommand", hookId: ".manifest", layer: "plugin", pluginId: PLUGIN } });
    expect(withTables((t) => t.installedOne(PLUGIN))).toMatchObject({ enabled: true, state: "active" });

    // The files back (a reinstall puts the same version's folder back): the guards run again.
    cpSync(away, storeDir(), { recursive: true });
    ok(await merge(b));
    ok(await edit(a, b.projectId, root));
    expect((await pluginRows(b)).map((h) => h.id)).toEqual(["gate", "guard", "seen"]);

    // Gone again; only a person's disable lifts the block.
    rmSync(storeDir(), { recursive: true });
    expect(details(await merge(b))).toMatchObject({ reason: "storeMissing" });
    ok(await confirmed(await srv().console(), "plugin.disable", { id: PLUGIN }));
    ok(await merge(b));
    ok(await edit(a, b.projectId, root));
  });

  test("store_missing_without_blocking_grants_lapses (#192): a plugin granted no blocking event blocks nothing when its folder is gone", { timeout: 30_000 }, async () => {
    const b = await boot({ ...spec, grants: [observe("SessionEnd")] });
    rmSync(storeDir(), { recursive: true });
    ok(await merge(b));
  });

  // The engine lists a dispatch's handlers once, then runs them in turn (#192 review): files that
  // go or come back between the listing and a handler's turn never let the call through.
  describe("files that change during a dispatch", () => {
    const row = { id: PLUGIN, version: "1.0.0", source: "registry", treeHash: "t", dir: `store/${PLUGIN}/1.0.0-t`, kind: "code", enabled: true, state: "active" } as InstalledFull;
    const manifest = () => join(storeDir(), "finisher-plugin.json");
    const writeManifest = () => {
      mkdirSync(storeDir(), { recursive: true });
      writeFileSync(manifest(), JSON.stringify({ id: PLUGIN, contributes: { hooks: [{ event: "PreCommand", handler: "guard" }, { event: "SessionEnd", handler: "seen" }] } }));
    };
    const source = (current: () => InstalledFull = () => row) =>
      makePluginHooks({
        serverData,
        tables: { installed: () => [current()], installedFull: () => current(), grants: () => [JSON.stringify(observe("PreCommand", "SessionEnd"))] } as never,
        rightsOf: () => ({ projects: "all" }) as never,
      });
    const hook = (event: HookEvent, id: string) => ({ layer: "plugin", source: PLUGIN, plugin: PLUGIN, event, id }) as unknown as ConfiguredHook;
    const at = { principal: CONSOLE } as unknown as HookAt;
    const req = (event: HookEvent) => ({ event, v: 1, payload: {} }) as unknown as PluginHookRequest;

    test("folder_gone_mid_chain_blocks_the_listed_handler: a real handler listed before the folder went stands as its blocker", async () => {
      writeManifest();
      const p = source();
      expect(p.rows().map((r) => r.handler)).toEqual(["guard", "seen"]);
      rmSync(storeDir(), { recursive: true });
      expect(await p.run(hook("PreCommand", "guard"), req("PreCommand"), at)).toMatchObject({ kind: "unavailable", closed: "storeMissing", closedInstall: { version: "1.0.0", bundled: false } });
      // An observe-only handler lapses.
      expect(await p.run(hook("SessionEnd", "seen"), req("SessionEnd"), at)).toMatchObject({ notRun: "notReceived" });
    });

    test("folder_gone_while_the_job_starts_is_store_missing: a job that fails because the folder went after the check blocks as storeMissing, not a single failure", async () => {
      writeManifest();
      const p = source();
      // The folder goes as the job is submitted; the job then fails as a process without its files would.
      p.bind({
        submit: () => Effect.sync(() => (rmSync(storeDir(), { recursive: true }), { id: "j1" }) as unknown as JobView),
        wait: () => Effect.succeed([{ id: "j1", state: "failed", error: { code: "PLUGIN_CRASHED" } }] as unknown as JobView[]),
        cancel: () => Effect.void,
      } as never);
      expect(await p.run(hook("PreCommand", "guard"), req("PreCommand"), at)).toMatchObject({ kind: "exit", closed: "storeMissing", closedInstall: { version: "1.0.0", bundled: false } });
    });

    test("handler_dropped_mid_chain_fails_closed: an update landing mid-chain that drops the listed guard fails that event once", async () => {
      writeManifest();
      let current = row;
      const p = source(() => current);
      expect(p.rows().map((r) => r.handler)).toEqual(["guard", "seen"]);
      // Version 2 renames its guard: the listed `guard` is no longer declared.
      const v2 = { ...row, version: "2.0.0", dir: `store/${PLUGIN}/2.0.0-t` } as InstalledFull;
      const v2Dir = join(serverData, "plugins", ...v2.dir.split("/"));
      mkdirSync(v2Dir, { recursive: true });
      writeFileSync(join(v2Dir, "finisher-plugin.json"), JSON.stringify({ id: PLUGIN, contributes: { hooks: [{ event: "PreCommand", handler: "guard-2" }] } }));
      current = v2;
      const r = await p.run(hook("PreCommand", "guard"), req("PreCommand"), at);
      expect(r).toMatchObject({ kind: "unavailable" });
      expect(r).not.toHaveProperty("notRun");
      // Not on an observe-only event, and the next listing names the new guard.
      expect(await p.run(hook("SessionEnd", "seen"), req("SessionEnd"), at)).toMatchObject({ notRun: "notReceived" });
      expect(p.rows().map((x) => x.handler)).toEqual(["guard-2"]);
    });

    test("grant_without_its_event_list_is_corrupt: a hooks:observe row with no hooks array guards every blocking event", () => {
      const [g] = grantsOf([JSON.stringify({ perm: "hooks:observe" })]);
      expect(g).toEqual({ perm: "hooks:observe", hooks: ["UserPrompt", "PreCommand", "PreMerge", "BranchReady", "PreRender"] });
      expect(grantsOf([JSON.stringify({ perm: "project:read" })])).toEqual([{ perm: "project:read" }]);
    });

    test("files_back_mid_chain_fail_closed: a stand-in listed while the manifest could not be read fails when it reads again", async () => {
      writeManifest();
      const good = readFileSync(manifest(), "utf8");
      writeFileSync(manifest(), "{ not json");
      const p = source();
      expect(p.rows().filter((r) => r.event === "PreCommand").map((r) => r.handler)).toEqual([UNREADABLE]);
      writeFileSync(manifest(), good);
      const r = await p.run(hook("PreCommand", UNREADABLE), req("PreCommand"), at);
      expect(r).toMatchObject({ kind: "unavailable" });
      expect(r).not.toHaveProperty("notRun");
      // The next listing has the real handlers again.
      expect(p.rows().map((x) => x.handler)).toEqual(["guard", "seen"]);
    });
  });

  test("in_flight_crash_loop_or_revocation_fails_closed: a hook job that fails PLUGIN_CRASH_LOOP or PLUGIN_REVOKED blocks; PLUGIN_DISABLED does not", () => {
    expect(jobFailure({ code: "PLUGIN_CRASH_LOOP" })).toMatchObject({ kind: "unavailable", closed: "crashLoop" });
    expect(jobFailure({ code: "PLUGIN_REVOKED" })).toMatchObject({ kind: "unavailable", closed: "revoked" });
    expect(jobFailure({ code: "PLUGIN_DISABLED" })).not.toHaveProperty("closed");
    expect(jobFailure({ code: "PLUGIN_CRASHED" })).toEqual({ kind: "exit", detail: "PLUGIN_CRASHED" });
  });

  test("not_received_stays_not_received: a crash-looped handler whose event is not granted, or out of reach, does not block", { timeout: 30_000 }, async () => {
    const b = await boot({ ...spec, grants: [observe("PreCommand")] });
    withTables((t) => t.setState(PLUGIN, true, "crashLoop", Date.now()));
    // `PreMerge` was never granted: the handler never guarded it.
    ok(await merge(b));
    const { session, a } = await started(b);
    expect(details(await edit(a, b.projectId, session.rootBranch!))).toMatchObject({ hook: name("guard"), reason: "crashLoop" });
  });
});

// A plugin's failing guard fails closed (owner, 2026-11-15; reverses 7F Decision 3's `allow` for
// plugin handlers): an agent could otherwise craft a command that crashes a `PreCommand` guard,
// or makes it answer garbage, and get the command through as often as it liked. Now it is
// `HOOK_BLOCKED` naming the plugin, the handler and why, every time; only a handler the manifest
// marks `onTimeout: allow` (advisory) lets the call through, with the failure's notice.
describe("a plugin's failing guard blocks (fail closed)", () => {
  const CRAFTED = "crash-me";
  /** The agent's commit whose author is the text that crashes the guard. */
  const crafted = async (c: NdjsonClient, projectId: string, on: string) => {
    const generation = await generationOf(srvLocal!, projectId, on);
    return c.call("tx.commit", { projectId, tx: { ...tx(id(), await head(srvLocal!, projectId, on), [insert(0, 1, assetOf.get(projectId))]), author: CRAFTED, branch: on }, generation });
  };
  const state = () => withTables((t) => t.installedOne(PLUGIN)?.state);

  test("crafted_crash_of_a_pre_command_guard_is_blocked_and_stays_blocked", { timeout: 60_000 }, async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [observe("PreCommand")], handlers: { guard: { crashOn: CRAFTED } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    // An ordinary edit passes the guard.
    ok(await edit(a, b.projectId, root));
    const before = await head(b.local, b.projectId, root);
    // Each crafted call crashes the handler and is blocked: nothing lands.
    for (let i = 0; i < 3; i++) {
      const e = await crafted(a, b.projectId, root);
      expect(code(e)).toBe("HOOK_BLOCKED");
      expect(details(e)).toMatchObject({ hook: name("guard"), reason: "failed", event: "PreCommand", layer: "plugin", plugin: PLUGIN, handler: "guard", failure: "exit" });
      expect(e.ok ? "" : e.error.message).toContain(`the plugin ${PLUGIN}'s handler guard crashed`);
      expect(e.ok ? "" : e.error.fix).toContain(`finisherd plugin disable ${PLUGIN}`);
      expect(e.ok ? "" : e.error.fix).toContain('"onTimeout": "allow"');
    }
    expect(await head(b.local, b.projectId, root)).toBe(before);
    // Three crashes make the project's crash loop (8J Task 1): the guard still stands (`plugin-closed.ts`), for any call.
    await until(() => withTables((t) => t.crashLoops.looped(PLUGIN, b.projectId)), "the crash loop");
    expect(state()).toBe("active");
    expect(details(await crafted(a, b.projectId, root))).toMatchObject({ hook: name("guard"), reason: "crashLoop" });
    expect(details(await edit(a, b.projectId, root))).toMatchObject({ hook: name("guard"), reason: "crashLoop" });
    expect(await head(b.local, b.projectId, root)).toBe(before);
    expect(stats().PreCommand).toMatchObject({ failures: 3, blocks: 5 });
    expect(auditRows("hook.block")).toHaveLength(5);
  });

  test("garbage_reply_of_a_pre_command_guard_is_blocked", { timeout: 30_000 }, async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [observe("PreCommand")], handlers: { guard: { reply: "not a reply" } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    for (let i = 0; i < 2; i++) {
      const e = await edit(a, b.projectId, root);
      expect(details(e)).toMatchObject({ hook: name("guard"), reason: "failed", plugin: PLUGIN, handler: "guard", failure: "invalid" });
      expect(e.ok ? "" : e.error.message).toContain("gave a bad reply");
    }
    expect(await head(b.local, b.projectId, root)).toBe(before);
  });

  test("cancelled_hook_job_fails_closed: the agent cannot cancel its own guard's job; a person's cancel blocks the call", { timeout: 60_000 }, async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard", timeoutS: 30 }], grants: [observe("PreCommand")], handlers: { guard: { sleepMs: 8000 } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    // A second connection with the same agent credential.
    const a2 = await srv().agent(credentialPath(srv().core.store.root, session.id));
    const running = async () => (await hookJobs(b)).find((j) => j.state === "running" || j.state === "queued");

    // The agent's own cancel is refused: the job is the agent's, but the host submitted it (`via`),
    // so cancelling it needs `jobs.control` (`jobs/access.ts`), which no session holds.
    const first = edit(a, b.projectId, root);
    const job = await until(running, "the guard's job");
    expect(job.owner).toMatchObject({ kind: "agent" });
    const refused = await a2.call("jobs.cancel", { job: job.id });
    expect(refused.ok).toBe(false);
    expect(code(refused)).toBe("SCOPE_DENIED");
    // The guard then answers `allow` and the commit lands.
    ok(await first);
    expect(await head(b.local, b.projectId, root)).toBe(before + 1);

    // A cancelled guard's job (here a person's cancel) fails closed: nothing is committed.
    const second = edit(a, b.projectId, root);
    const next = await until(async () => (await hookJobs(b)).find((j) => j.id !== job.id && (j.state === "running" || j.state === "queued")), "the second guard's job");
    ok(await b.local.call("jobs.cancel", { job: next.id }));
    const blocked = await second;
    expect(code(blocked)).toBe("HOOK_BLOCKED");
    expect(details(blocked)).toMatchObject({ hook: name("guard"), reason: "failed", plugin: PLUGIN, handler: "guard", failure: "unavailable" });
    expect(await head(b.local, b.projectId, root)).toBe(before + 1);
  });

  test("plan_session_calls_reach_guards (#21): a guard receives a plan session's branch.list, under its base branch read-only", { timeout: 30_000 }, async () => {
    const write: Permission = { perm: "project:write" };
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [{ perm: "project:read" }, write, observe("PreCommand")] });
    const { session, a } = await started(b, "plan");
    expect(session.mode).toBe("plan");
    ok(await a.call("branch.list", { projectId: b.projectId }));
    // The owner's decision (2026-11-18): a plan session's rights reach its base branch read-only,
    // so the guard is delivered its calls. Its job is the session's, with no write right even
    // though the plugin was granted project:write (plan_session_reach_is_read_only).
    const mine = await until(async () => {
      const js = (await hookJobs(b)).filter((j) => j.owner.id === session.id);
      return js.length > 0 && js.every((j) => j.state === "succeeded") ? js : undefined;
    }, "the guard's job");
    expect((mine[0]!.params as { request: HookRequest }).request.event).toBe("PreCommand");
    expect(mine[0]!.rights).toMatchObject({ principal: { kind: "agent", id: session.id }, projects: [b.projectId], branchReach: { rootBranch: session.base.branch, subtree: false } });
    expect(mine[0]!.rights?.scopes).toEqual(["project.read"]);
  });

  test("draft_session_meets_an_allowing_guard: the guard's job is the session's, through the host", { timeout: 30_000 }, async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard" }], grants: [observe("PreCommand")] });
    const { session, a } = await started(b);
    ok(await a.call("branch.list", { projectId: b.projectId }));
    expect((await hookJobs(b)).find((j) => j.owner.id === session.id)).toMatchObject({ state: "succeeded", via: { plugin: expect.stringContaining(PLUGIN) } });
  });

  test("advisory_guard_with_on_timeout_allow_lets_the_crafted_command_through_with_the_notice", { timeout: 30_000 }, async () => {
    const b = await boot({ hooks: [{ event: "PreCommand", handler: "guard", onTimeout: "allow" }], grants: [observe("PreCommand")], handlers: { guard: { crashOn: CRAFTED } } });
    const { session, a } = await started(b);
    const root = session.rootBranch!;
    const before = await head(b.local, b.projectId, root);
    ok(await crafted(a, b.projectId, root));
    expect(await head(b.local, b.projectId, root)).toBe(before + 1);
    await until(() => hookNotices(session.id).find((h) => h.failed !== undefined), "the failed notice");
    expect(hookNotices(session.id)).toContainEqual(expect.objectContaining({ event: "PreCommand", id: name("guard"), layer: "plugin", failed: "exit" }));
    expect(stats().PreCommand).toMatchObject({ failures: 1, blocks: 0 });
    expect(auditRows("hook.block")).toEqual([]);
  });
});
