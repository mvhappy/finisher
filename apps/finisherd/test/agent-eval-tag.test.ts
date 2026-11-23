// The eval tag on sessions (plan 7H Task 6, Decision 12; spec 7 §14): `agent.session.start`
// takes `eval {runId, taskId, variant}` from a person at the server (`console`, `local`), records
// it with `trigger: eval` (agent migration 0014), and refuses it from an `agent` or `device`
// principal (`SCOPE_DENIED {reason: evalTag}`). The tag is ids and the variant only, never text.
// Sessions run on the scripted `fake` harness (a test-hooks build, `FIN_TEST_HOOKS=1`).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Principal, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import type { FakeScript } from "../src/agent/fake.ts";
import { evalTagRefusal } from "../src/agent/rpc.ts";
import type { AgentStore } from "../src/agent/store.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { agent0014 } from "../src/control/migrations/agent/0014.ts";
import { AgentServer, code, open } from "./support/agent-server.ts";
import { addAsset, commit, type Exit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
const SCRIPT: FakeScript = { name: "main", turns: [[{ emit: [msg("on it"), { type: "turnCompleted", stopReason: "endTurn" }] }]] };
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

async function setUp() {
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

describe("the eval tag", () => {
  test("eval_tag_from_console_recorded: the owner's console and local start one; trigger eval, the tag kept, read back", async () => {
    const { local, owner, projectId } = await setUp();
    for (const c of [owner, local]) {
      const r = ok<{ session: Session }>(await start(c, projectId, { prompt: BRIEF, eval: TAG }));
      expect(r.session).toMatchObject({ trigger: "eval", eval: TAG });
      // From the store again (the row, not the answer): `agent.session.get` and the list.
      const got = ok<{ session: Session }>(await local.call("agent.session.get", { sessionId: r.session.id })).session;
      expect(got.trigger).toBe("eval");
      expect(got.eval).toEqual(TAG);
      expect(store().get(r.session.id)).toMatchObject({ trigger: "eval", eval: TAG });
    }
    // A session started without it has neither.
    const plain = ok<{ session: Session }>(await start(owner, projectId));
    expect(plain.session.trigger).toBeUndefined();
    expect(plain.session.eval).toBeUndefined();
  });

  test("eval_tag_from_agent_refused: a session's own start (a spawn) is SCOPE_DENIED {reason: evalTag}; nothing is opened", async () => {
    const { local, projectId } = await setUp();
    const opened = await open(server.core, local, projectId, { harness: "fake" });
    const a = await server.agent(opened.credentialPath);
    const before = sessionCount();
    const r = await start(a, projectId, { prompt: "a child's brief", eval: TAG });
    expect(code(r)).toBe("SCOPE_DENIED");
    expect(errOf(r)?.details).toMatchObject({ tag: "agent.session.start", principal: "agent", reason: "evalTag" });
    expect(sessionCount()).toBe(before);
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
      { ...TAG, variant: "v".repeat(129) },
      { runId: TAG.runId, taskId: TAG.taskId },
    ]) {
      expect(code(await start(owner, projectId, { prompt: BRIEF, eval: bad })), JSON.stringify(bad)).toBe("INVALID_REQUEST");
    }
    expect(sessionCount()).toBe(before);
    // An accepted one: the first prompt is the brief as given, and no node carries the tag.
    const r = ok<{ session: Session; run?: { id: string } }>(await start(owner, projectId, { prompt: BRIEF, eval: TAG }));
    expect(r.run).toBeDefined();
    const nodes = store().nodes(r.session.id, 1, 50);
    expect((nodes.find((n) => n.kind === "userMessage")?.payload as { text?: string }).text).toBe(BRIEF);
    const all = JSON.stringify(nodes);
    for (const v of [TAG.runId, TAG.variant, "evalTag"]) expect(all).not.toContain(v);
    // The row stores exactly the three keys: another key is dropped as on every RPC payload.
    expect(Object.keys(store().get(r.session.id)!.eval!).sort()).toEqual(["runId", "taskId", "variant"]);
    const extra = ok<{ session: Session }>(await start(owner, projectId, { eval: { ...TAG, brief: BRIEF, prompt: BRIEF } }));
    expect(extra.session.eval).toEqual(TAG);
    expect(store().get(extra.session.id)!.eval).toEqual(TAG);
  });
});

describe("agent migration 0014", () => {
  test("adds sessions.eval, NULL for rows before it; the chain is at 14 and readers from 8 still read it", async () => {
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
    expect(AGENT_MIGRATIONS.at(-1)).toBe(agent0014);
    const { CONTROL_CHAINS } = await import("../src/control/migrations.ts");
    expect(CONTROL_CHAINS.get("agent")).toMatchObject({ formatVersion: 14, minReaderVersion: 8 });
  });
});
