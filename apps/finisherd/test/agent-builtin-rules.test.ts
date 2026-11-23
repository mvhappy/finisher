// The built-in loop's workspace tools meet the path rules (#371; spec agent §7.4): each
// `workspace_read|write|list` call is decided by the same engine as a CLI's request
// (`providerPermissions`) before it runs: a deny is a tool error naming the rule, an ask a
// `provider` card the call waits on, an allow runs it.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Principal, Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { AgentApprovals } from "../src/agent/approvals.ts";
import { waitingOnApprovals } from "../src/agent/builtin/approval-wait.ts";
import type { ModelClient, ModelResult, ModelStreamEvent } from "../src/agent/builtin/compat.ts";
import { BuiltinAdapter } from "../src/agent/builtin/loop.ts";
import type { ModelRequest, ToolCall as ModelToolCall } from "../src/agent/builtin/request.ts";
import { builtinTools } from "../src/agent/builtin/tools.ts";
import { ruledWorkspaceTools } from "../src/agent/builtin/workspace-rules.ts";
import { Catalogue, ZERO_USAGE } from "../src/agent/catalogue/catalogue.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { cataloguePricing } from "../src/agent/runtime-deps.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { fixedGateway } from "../src/secrets/gateway.ts";
import { makeRuntime, META, PEOPLE } from "./support/runtime-doubles.ts";

const KEY = Buffer.alloc(32, 3);
const PERSON: Principal = { kind: "console", id: "owner", scopes: [], projects: "*", branches: "*", human: true };
const SECRET = "BEGIN PRIVATE KEY 1234";
const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "local", source: "test", createdAt: 0 });
const source = (rules: Rule[]): RuleSource => ({ layers: () => ({ rules, projects: new Map() }) });

const CATALOGUE = Catalogue.load(fileURLToPath(new URL("./fixtures/catalogue.test.json", import.meta.url)), {
  extra: [{ id: "acme-closed/big", window: 8192, price: { input: 1_000_000, output: 2_000_000, cacheRead: 100_000, cacheWrite: 1_250_000 } }],
});

let dir: string;
let proj: string;
let control: ControlStore;
let clock: ReturnType<typeof manualClock>;
let store: AgentStore;
const cleanups: (() => Promise<void>)[] = [];

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-builtin-rules-"));
  proj = join(dir, "proj");
  clock = manualClock(Date.now());
  control = openControlStore(dir, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, dir, clock, systemIds(clock));
});

afterEach(async () => {
  for (const c of cleanups.splice(0)) await c();
  await control.close();
  rmSync(dir, { recursive: true, force: true });
});

async function until(f: () => boolean, what: string, ms = 5000): Promise<void> {
  const t0 = Date.now();
  while (!f()) {
    if (Date.now() - t0 > ms) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 5));
  }
}

function result(calls: Array<[string, string, unknown]>): ModelResult {
  const toolCalls: ModelToolCall[] = calls.map(([id, name, input]) => ({ id, name, arguments: JSON.stringify(input) }));
  return {
    text: calls.length > 0 ? "" : "Done.",
    toolCalls,
    reasoningText: "",
    reasoning: [],
    stopReason: toolCalls.length > 0 ? "toolUse" : "endTurn",
    usage: { ...ZERO_USAGE, input: 10, output: 5 },
    usageEstimated: false,
    capture: { request: "{}", response: [] },
    bodyHash: "blake3:00",
    latencyMs: 1,
  };
}

function scripted(replies: ModelResult[]): ModelClient & { requests: ModelRequest[] } {
  const requests: ModelRequest[] = [];
  return {
    preset: "openrouter",
    warnings: [],
    requests,
    wireBody: (req) => req as unknown as Record<string, unknown>,
    async *stream(req): AsyncIterable<ModelStreamEvent> {
      requests.push(structuredClone(req));
      yield { type: "done", result: replies[Math.min(requests.length - 1, replies.length - 1)]! };
    },
  };
}

const workspaceOf = (s: Session) => join(proj, "workspace", s.id);

/** A built-in session whose model makes `calls` in one turn, its tools wired as `wiring.ts` wires them. */
async function builtinRun(rules: Rule[], calls: Array<[string, string, unknown]>) {
  const client = scripted([result(calls), result([])]);
  const permissions = providerPermissions({ rules: source(rules), dirOf: () => proj });
  let approvals: AgentApprovals | undefined;
  const tools = ruledWorkspaceTools(builtinTools({ finPath: "/x" }), { permissions, approvals: () => approvals, session: (id) => store.get(id), key: KEY, consume: (id) => void store.consumeApproval(id), slice: 40 });
  const h = makeRuntime({ store, control }, BuiltinAdapter({ catalogue: CATALOGUE, finPath: "/x", gateway: fixedGateway(() => client) }), {
    clock,
    tools: { builtin: waitingOnApprovals(tools, () => approvals, 40) },
    pricing: cataloguePricing(CATALOGUE),
    environment: {
      prepare: async (s) => {
        const ws = workspaceOf(s);
        mkdirSync(join(ws, "sub"), { recursive: true });
        writeFileSync(join(ws, "a.key"), SECRET);
        writeFileSync(join(ws, "sub", "a.key"), SECRET);
        writeFileSync(join(ws, "notes.txt"), "plain notes");
        return { system: "You are the editor.", cwd: ws, env: { FIN_SESSION: s.id } };
      },
    },
  });
  approvals = new AgentApprovals({ control, store, clock, opened: (s, a, node) => h.runtime.approvalOpened(s, a, node), approve: (id, d, by) => h.runtime.approve(id, d, {}, by) });
  cleanups.push(() => h.runtime.close());
  await h.runtime.boot();
  const { session: s } = await Effect.runPromise(h.runtime.start({ projectId: "P1", harness: "builtin", model: "acme-closed/big", prompt: "go" }, PEOPLE, META));
  const done = () => until(() => store.get(s.id)!.status === "idle" && store.nodes(s.id).some((n) => n.kind === "assistantMessage"), "idle");
  const results = () => store.nodes(s.id).filter((n) => n.kind === "toolResult").map((n) => n.payload as { ok: boolean; output: Record<string, unknown> });
  return { s, client, approvals: approvals!, permissions, done, results };
}

/** The tool result of the model's call `providerId`. */
const resultOf = (s: Session, providerId: string) => store.nodes(s.id).find((n) => n.kind === "toolResult" && n.providerId === providerId)?.payload as { ok: boolean; output: Record<string, unknown> } | undefined;

const errorOf = (r: { output: Record<string, unknown> }) => r.output.error as { code: string; message: string; details: Record<string, unknown> };

describe("built-in workspace tools under the path rules", () => {
  test("workspace_read of a.key under deny tool:Read(*.key) is a tool error naming the rule, with no content", async () => {
    const h = await builtinRun([rule("keys", "deny", "tool:Read(*.key)")], [["c1", "workspace_read", { path: "a.key" }]]);
    await h.done();
    const [r] = h.results();
    expect(r).toMatchObject({ ok: false, output: { exit: 7, error: { code: "RULE_DENIED", details: { rule: "keys", layer: "local" } } } });
    expect(errorOf(r!).message).toContain("keys");
    // The model's answer names no host path (`path-free.ts`).
    expect(JSON.stringify(r)).not.toContain(dir);
    expect(JSON.stringify(r)).not.toContain(SECRET);
    // The model saw the denial, never the file.
    expect(JSON.stringify(h.client.requests[1]!.messages)).toContain("RULE_DENIED");
    expect(JSON.stringify(h.client.requests[1]!.messages)).not.toContain(SECRET);
  });

  test("workspace_list under a deny path rule is refused", async () => {
    const h = await builtinRun([rule("keys", "deny", "tool:Read(*.key)")], [["c1", "workspace_list", {}]]);
    await h.done();
    const [r] = h.results();
    expect(r).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED", details: { rule: "keys" } } } });
    expect(JSON.stringify(r)).not.toContain("notes.txt");
    expect(JSON.stringify(r)).not.toContain(dir);
  });

  async function askedWrite(decision: "allow" | "deny") {
    const h = await builtinRun([rule("drafts", "ask", "tool:Write(drafts/*)")], [["c1", "workspace_write", { path: "drafts/cut.md", content: "the cut" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    expect(card).toMatchObject({ kind: "provider", status: "open", subject: { rpc: "provider.request", rule: "drafts", layer: "local", args: { path: "drafts/cut.md", content: "the cut" } } });
    expect(store.get(h.s.id)!.status).toBe("waitingApproval");
    // Nothing ran while the card waits.
    await new Promise((r) => setTimeout(r, 120));
    expect(existsSync(join(workspaceOf(h.s), "drafts", "cut.md"))).toBe(false);
    expect(h.results()).toHaveLength(0);
    await Effect.runPromise(h.approvals.answer(card.id, decision, PERSON));
    await h.done();
    return { h, card };
  }

  test("workspace_write under an ask rule raises a card and runs only after an allow", async () => {
    const { h, card } = await askedWrite("allow");
    expect(readFileSync(join(workspaceOf(h.s), "drafts", "cut.md"), "utf8")).toBe("the cut");
    expect(h.results()[0]).toMatchObject({ ok: true });
    // The allow granted this call only.
    expect(store.approval(card.id)!.consumedAt).toBeTypeOf("number");
  });

  test("workspace_write under an ask rule that a person denies never runs", async () => {
    const { h } = await askedWrite("deny");
    expect(existsSync(join(workspaceOf(h.s), "drafts", "cut.md"))).toBe(false);
    expect(h.results()[0]).toMatchObject({ ok: false, output: { exit: 7, error: { code: "APPROVAL_DENIED", details: { decision: "deny" } } } });
  });

  test("an unrelated rule leaves the call allowed", async () => {
    // A read rule on another folder, a write rule, another tool's rule: none is these calls'.
    // (A folder-less read rule such as `*.pem` would hold for every listing: `path-rules.ts` "Searches".)
    const rules = [rule("other", "deny", "tool:Read(other/*)"), rule("keyWrites", "deny", "tool:Write(*.key)"), rule("fetch", "ask", "tool:WebFetch")];
    const h = await builtinRun(rules, [["c1", "workspace_read", { path: "a.key" }], ["c2", "workspace_list", { path: "sub" }]]);
    await h.done();
    const read = resultOf(h.s, "c1");
    expect(read).toMatchObject({ ok: true });
    expect(JSON.stringify(read)).toContain(SECRET);
    expect(resultOf(h.s, "c2")).toMatchObject({ ok: true });
    expect(JSON.stringify(resultOf(h.s, "c2"))).toContain("a.key");
    expect(store.approvals(h.s.id)).toHaveLength(0);
  });

  test("a call in a workspace subfolder matches relative rules as a CLI request does", async () => {
    const rules = [rule("subkeys", "deny", "tool:Read(sub/*.key)")];
    const h = await builtinRun(rules, [["c1", "workspace_read", { path: "sub/a.key" }], ["c2", "workspace_read", { path: "a.key" }]]);
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED", details: { rule: "subkeys" } } } });
    expect(resultOf(h.s, "c2")).toMatchObject({ ok: true });
    // The same rules decide a CLI's Read of the same relative paths alike.
    const s = store.get(h.s.id)!;
    expect(await Effect.runPromise(h.permissions.decideProviderRequest(s, { tool: "Read", input: { file_path: "sub/a.key" } }))).toBe("deny");
    expect(await Effect.runPromise(h.permissions.decideProviderRequest(s, { tool: "Read", input: { file_path: "a.key" } }))).toBe("allow");
  });
});
