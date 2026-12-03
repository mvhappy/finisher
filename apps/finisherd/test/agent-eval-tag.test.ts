// The eval tag on sessions (plan 7H Task 6, Decision 12; spec 7 §14): `agent.session.start`
// takes `eval {runId, taskId, variant}` from a person at the server (`console`, `local`), records
// it with `trigger: eval` (agent migration 0014), and refuses it from an `agent` or `device`
// principal (`SCOPE_DENIED {reason: evalTag}`) at the chain's stage 4, before any rule's ask. The
// tag is three bounded tokens, never text. An eval session's child inherits it, and no eval
// session writes to the agent-trace store, even with training on (Decision 12).
// Sessions run on the scripted `fake` harness (a test-hooks build, `FIN_TEST_HOOKS=1`).
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Principal, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { FakeScript } from "../src/agent/fake.ts";
import { credentialPath } from "../src/agent/credentials.ts";
import { evalTagRefusal } from "../src/agent/eval-tag.ts";
import type { AgentStore } from "../src/agent/store.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { agent0014 } from "../src/control/migrations/agent/0014.ts";
import { agentEntries } from "./support/agent-journal.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { pairDevice } from "./support/device.ts";
import { addAsset, commit, confirmed, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
const SCRIPT: FakeScript = { name: "main", turns: [[{ emit: [msg("on it"), { type: "turnCompleted", stopReason: "endTurn" }] }]] };
/** A run that never ends by itself: the session stays `running` (a parent spawns from its run). */
const WORKING: FakeScript = { name: "working", turns: [[{ emit: [msg("working")] }, { awaitAnswer: "never" }]] };
const TAG = { runId: "2026-11-23-a1", taskId: "title-card", variant: "fake:oracle+fin=0123456789ab" } as const;
const BRIEF = "Add a 3 s title card that reads Hello.";

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});
beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-eval-tag-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData, { timers: false, fakeScripts: [SCRIPT] });
});
afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

async function setUp(o: { scripts?: FakeScript[]; privacy?: object } = {}) {
  if (o.scripts !== undefined) server.agentOptions = { ...server.agentOptions, fakeScripts: o.scripts };
  if (o.privacy !== undefined) writeFileSync(join(server.serverData, "settings.json"), JSON.stringify({ privacy: o.privacy }));
  await server.start();
  const local = await server.local();
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaa0", 0, [addAsset()])));
  return { local, owner: await server.console(), projectId };
}

const start = (c: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) => c.call("agent.session.start", { projectId, harness: "fake", ...more });
const store = () => (server.agents.runtime as unknown as { store: AgentStore }).store;
const sessionCount = () => store().list({ limit: 200 }).sessions.length;
const errOf = (e: Exit) => (e.ok ? undefined : e.error);
/** Every session folder (each holds its credential file) and every `agent.*` branch of the project. */
const credentials = () => readdirSync(store().root).length;
const agentBranches = async (c: NdjsonClient, projectId: string) =>
  ok<{ branches: Array<{ name: string }> }>(await c.call("branch.list", { projectId, all: true })).branches.filter((b) => b.name.startsWith("agent.")).length;

async function until<A>(f: () => A | undefined | false, what: string, ms = 8000): Promise<A> {
  const t0 = Date.now();
  for (;;) {
    const v = f();
    if (v !== undefined && v !== false) return v;
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 10));
  }
}

/** A root session the owner started, running (its run never ends), and its credential's client. */
async function running(owner: NdjsonClient, projectId: string, more: Record<string, unknown> = {}) {
  const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await start(owner, projectId, { prompt: "go", ...more }));
  await until(() => store().get(session.id)?.status === "running", `${session.id} running`);
  return { session, client: await server.agent(credentialPath(store().root, session.id)) };
}

describe("the eval tag", () => {
  test("eval_tag_from_console_recorded: the owner's console and local start one; trigger eval, the tag kept, read back", async () => {
    const { local, owner, projectId } = await setUp();
    for (const c of [owner, local]) {
      const r = ok<{ sessionInfo: Session }>(await start(c, projectId, { prompt: BRIEF, eval: TAG }));
      expect(r.sessionInfo).toMatchObject({ trigger: "eval", eval: TAG });
      // From the store again (the row, not the answer): `agent.session.get` and the list.
      const got = ok<{ sessionInfo: Session }>(await local.call("agent.session.get", { sessionId: r.sessionInfo.id })).sessionInfo;
      expect(got.trigger).toBe("eval");
      expect(got.eval).toEqual(TAG);
      expect(store().get(r.sessionInfo.id)).toMatchObject({ trigger: "eval", eval: TAG });
    }
    // A session started without it has neither.
    const plain = ok<{ sessionInfo: Session }>(await start(owner, projectId));
    expect(plain.sessionInfo.trigger).toBeUndefined();
    expect(plain.sessionInfo.eval).toBeUndefined();
  });

  test("eval_tag_from_agent_refused: a session's own start (a spawn) is SCOPE_DENIED {reason: evalTag}; nothing is opened", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId, { harness: "fake" });
    const a = await server.agent(opened.credentialPath);
    const before = [sessionCount(), credentials(), await agentBranches(local, projectId)];
    const r = await start(a, projectId, { prompt: "a child's brief", eval: TAG });
    expect(code(r)).toBe("SCOPE_DENIED");
    expect(errOf(r)?.details).toMatchObject({ tag: "agent.session.start", principal: "agent", reason: "evalTag" });
    expect([sessionCount(), credentials(), await agentBranches(local, projectId)]).toEqual(before);
  });

  test("eval_tag_from_agent_refused: before the policy stage: a running session under an ask rule for the start gets SCOPE_DENIED, no card, no branch, no credential", async () => {
    const { local, owner, projectId } = await setUp({ scripts: [WORKING] });
    const parent = await running(owner, projectId);
    ok(await confirmed(owner, "agent.rules.add", { effect: "ask", command: "rpc:agent.session.start", sessionId: parent.session.id }));
    const [sessions, creds, branches] = [sessionCount(), credentials(), await agentBranches(local, projectId)];
    const r = await start(parent.client, projectId, { role: "fixer", prompt: "a child's brief", eval: TAG });
    expect(code(r)).toBe("SCOPE_DENIED");
    expect(errOf(r)?.details).toMatchObject({ tag: "agent.session.start", principal: "agent", reason: "evalTag" });
    // No approval was asked for: no card (whose subject would carry the tag), the parent still runs.
    expect(store().approvals(parent.session.id)).toEqual([]);
    expect(store().get(parent.session.id)!.status).toBe("running");
    expect([sessionCount(), credentials(), await agentBranches(local, projectId)]).toEqual([sessions, creds, branches]);
    // The rule matches the start: without the tag the same call waits on a card.
    expect(code(await start(parent.client, projectId, { role: "fixer", prompt: "a child's brief" }))).toBe("APPROVAL_PENDING");
    const cards = store().approvals(parent.session.id);
    expect(cards).toHaveLength(1);
    expect(JSON.stringify(cards[0]!.subject)).not.toContain(TAG.runId);
  });

  test("eval_tag_from_agent_refused: a device credential through the RPC is SCOPE_DENIED {reason: evalTag}; nothing is opened", async () => {
    const { local, projectId } = await setUp();
    const { device } = await pairDevice(server);
    const ws = await device.ws();
    try {
      const [sessions, creds, branches] = [sessionCount(), credentials(), await agentBranches(local, projectId)];
      const exit = (await ws.call("agent.session.start", { projectId, harness: "fake", prompt: BRIEF, eval: TAG })).exit as { _tag: string; cause?: unknown };
      expect(exit._tag).toBe("Failure");
      const cause = JSON.stringify(exit.cause);
      expect(/"code":"([A-Z_]+)"/.exec(cause)?.[1]).toBe("SCOPE_DENIED");
      expect(cause).toContain('"reason":"evalTag"');
      expect(cause).toContain('"principal":"device"');
      expect([sessionCount(), credentials(), await agentBranches(local, projectId)]).toEqual([sessions, creds, branches]);
    } finally {
      ws.close();
    }
  });

  test("eval_tag_from_agent_refused: only console and local may tag; a device, an agent, mcp and plugin are refused", () => {
    const p = (kind: Principal["kind"]): Principal => ({ kind, id: "01x0000000000000000000000a", scopes: ["agent.run"], projects: "*", branches: "*", human: kind !== "agent" });
    for (const kind of ["console", "local"] as const) expect(evalTagRefusal(p(kind)), kind).toBeUndefined();
    for (const kind of ["device", "agent", "mcp", "plugin", "anonymous"] as const) {
      expect(evalTagRefusal(p(kind)), kind).toMatchObject({ code: "SCOPE_DENIED", details: { tag: "agent.session.start", principal: kind, reason: "evalTag" } });
    }
  });

  test("eval_tag_is_not_content: the tag holds ids and the variant only; text and long values are refused, other keys dropped; it never reaches the conversation", async () => {
    const { owner, projectId } = await setUp();
    const before = sessionCount();
    for (const bad of [
      { ...TAG, variant: `fake:oracle ${BRIEF}` },
      { ...TAG, taskId: BRIEF },
      { ...TAG, runId: "../x" },
      { ...TAG, runId: "r".repeat(65) },
      { ...TAG, variant: "v".repeat(257) },
      { ...TAG, variant: "local:a\tb" },
      // DEL, a C1 control, a zero-width space, a bidi override and an isolate.
      ...["\u007f", "\u0085", "\u200b", "\u202e", "\u2066"].map((c) => ({ ...TAG, variant: `local:a${c}b` })),
      { runId: TAG.runId, taskId: TAG.taskId },
    ]) {
      expect(code(await start(owner, projectId, { prompt: BRIEF, eval: bad })), JSON.stringify(bad)).toBe("INVALID_REQUEST");
    }
    expect(sessionCount()).toBe(before);
    // An accepted one: the first prompt is the brief as given, and no node carries the tag.
    const r = ok<{ sessionInfo: Session; runInfo?: { id: string } }>(await start(owner, projectId, { prompt: BRIEF, eval: TAG }));
    expect(r.runInfo).toBeDefined();
    const nodes = store().nodes(r.sessionInfo.id, 1, 50);
    expect((nodes.find((n) => n.kind === "userMessage")?.payload as { text?: string }).text).toBe(BRIEF);
    const all = JSON.stringify(nodes);
    for (const v of [TAG.runId, TAG.variant, "evalTag"]) expect(all).not.toContain(v);
    // The row stores exactly the three keys: another key is dropped as on every RPC payload.
    expect(Object.keys(store().get(r.sessionInfo.id)!.eval!).sort()).toEqual(["runId", "taskId", "variant"]);
    const extra = ok<{ sessionInfo: Session }>(await start(owner, projectId, { eval: { ...TAG, brief: BRIEF, prompt: BRIEF } }));
    expect(extra.sessionInfo.eval).toEqual(TAG);
    expect(store().get(extra.sessionInfo.id)!.eval).toEqual(TAG);
  });
});

describe("eval sessions never feed training (Decision 12)", () => {
  test("the variant takes any model id the planner takes: a local one of 200 characters, not ASCII, with a fin build", async () => {
    const { owner, projectId } = await setUp();
    const variant = `local:${"é".repeat(199)}x+fin=0123456789ab`;
    const r = ok<{ sessionInfo: Session }>(await start(owner, projectId, { eval: { ...TAG, variant } }));
    expect(store().get(r.sessionInfo.id)!.eval).toEqual({ ...TAG, variant });
  });

  test("a stored tag that is not an EvalTag (a corrupt row) is left out of the session, never thrown on each list", async () => {
    const { owner, projectId } = await setUp();
    const id = ok<{ sessionInfo: Session }>(await start(owner, projectId, { eval: TAG })).sessionInfo.id;
    await server.stop();
    for (const bad of ["{not json", JSON.stringify({ ...TAG, variant: "has space" }), "null"]) {
      const db = new DatabaseSync(join(server.serverData, "control.db"));
      db.prepare("UPDATE sessions SET eval = ? WHERE id = ?").run(bad, id);
      db.close();
      await server.start();
      const local = await server.local();
      const listed = ok<{ sessions: Session[] }>(await local.call("agent.session.list", { projectId })).sessions.find((s) => s.id === id);
      expect(listed, bad).toMatchObject({ trigger: "eval" });
      expect(listed?.eval, bad).toBeUndefined();
      await server.stop();
    }
  });

  test("eval_child_inherits_tag: a running eval session's child is tagged as its root; neither writes to agent-traces with training on", async () => {
    const { owner, projectId } = await setUp({ scripts: [WORKING], privacy: { diagnostics: "on", training: "on" } });
    const root = await running(owner, projectId, { eval: TAG });
    const child = ok<{ sessionInfo: Session }>(await start(root.client, projectId, { role: "fixer", prompt: "a child's brief" })).sessionInfo;
    expect(child).toMatchObject({ parent: root.session.id, trigger: "eval", eval: TAG });
    expect(store().get(child.id)).toMatchObject({ trigger: "eval", eval: TAG });
    // A session without the tag, last: once its entries are in the trace store, the others' would be.
    const plain = await running(owner, projectId);
    const sd = server.serverData;
    const phase = (sub: "events" | "agent-traces", sessionId: string) => agentEntries(sd, sub).find((e) => e.kind === "agent.session" && e.payload.sessionId === sessionId);
    await until(() => phase("agent-traces", plain.session.id), "the plain session's trace entry");
    await until(() => phase("events", child.id), "the child's agent.session");
    expect(phase("events", root.session.id)?.payload).toMatchObject({ trigger: "eval" });
    expect(phase("events", child.id)?.payload).toMatchObject({ trigger: "subagent", parent: root.session.id });
    const traced = JSON.stringify(agentEntries(sd, "agent-traces"));
    for (const id of [root.session.id, child.id]) expect(traced).not.toContain(id);
  });
  test("eval_child_inherits_tag: a child of an eval root whose stored tag is corrupt is an eval session too, untagged; nothing reaches agent-traces", async () => {
    const { owner, projectId } = await setUp({ scripts: [WORKING], privacy: { diagnostics: "on", training: "on" } });
    const root = await running(owner, projectId, { eval: TAG });
    const db = new DatabaseSync(join(server.serverData, "control.db"));
    db.prepare("UPDATE sessions SET eval = ? WHERE id = ?").run("{not json", root.session.id);
    db.close();
    expect(store().get(root.session.id)).toMatchObject({ trigger: "eval" });
    expect(store().get(root.session.id)!.eval).toBeUndefined();
    const child = ok<{ sessionInfo: Session }>(await start(root.client, projectId, { role: "fixer", prompt: "a child's brief" })).sessionInfo;
    expect(store().get(child.id)).toMatchObject({ parent: root.session.id, trigger: "eval" });
    expect(store().get(child.id)!.eval).toBeUndefined();
    const plain = await running(owner, projectId);
    const sd = server.serverData;
    const phase = (sub: "events" | "agent-traces", sessionId: string) => agentEntries(sd, sub).find((e) => e.kind === "agent.session" && e.payload.sessionId === sessionId);
    await until(() => phase("agent-traces", plain.session.id), "the plain session's trace entry");
    await until(() => phase("events", child.id), "the child's agent.session");
    const traced = JSON.stringify(agentEntries(sd, "agent-traces"));
    for (const id of [root.session.id, child.id]) expect(traced).not.toContain(id);
  });
});

describe("agent migration 0014", () => {
  test("adds sessions.eval, NULL for rows before it; frozen as step 14", async () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS.filter((m) => m.n < 14)) m.up(db);
    const insert = (sid: string) =>
      db
        .prepare(
          `INSERT INTO sessions (id, projectId, harness, provider, model, weights, role, mode, baseBranch, baseSeq, status, credentialId, budget, usage, createdBy, createdAt)
           VALUES (?, 'p', 'builtin', 'openrouter', 'm', 'closed', 'editor', 'draft', 'main', 0, 'idle', ?, '{}', '{}', '{}', 0)`,
        )
        .run(sid, sid);
    insert("old");
    agent0014.up(db);
    insert("new");
    expect(db.prepare("SELECT id, trigger, eval FROM sessions ORDER BY id").all()).toEqual([
      { id: "new", trigger: null, eval: null },
      { id: "old", trigger: null, eval: null },
    ]);
    db.close();
    expect(AGENT_MIGRATIONS[13]).toBe(agent0014);
    const { CONTROL_CHAINS } = await import("../src/control/migrations.ts");
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ formatVersion: 25, minReaderVersion: 25 });
  });
});
