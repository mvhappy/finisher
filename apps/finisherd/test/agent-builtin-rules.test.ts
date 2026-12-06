// The built-in loop's workspace tools meet the path rules (#371; spec agent §7.4): each
// `workspace_read|write|list` call is decided by the same engine as a CLI's request
// (`providerPermissions`) before it runs: a deny is a tool error naming the rule, an ask a
// `provider` card the call waits on, an allow runs it.
import { execFileSync } from "node:child_process";
import { existsSync, linkSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { type Approval, type FinError, type Principal, type Rule, RuleCommand, type Session } from "@finisher/contracts";
import { Effect, Schema } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import type { Audit } from "../src/control/audit.ts";
import { finError } from "../src/errors.ts";
import { AgentApprovals, scopesOf, subjectOf, type WaitOutcome } from "../src/agent/approvals/index.ts";
import type { ModelClient, ModelResult, ModelStreamEvent } from "../src/agent/builtin/compat.ts";
import { BuiltinAdapter } from "../src/agent/builtin/loop.ts";
import type { ModelRequest, ToolCall as ModelToolCall } from "../src/agent/builtin/request.ts";
import { waitingOnApprovals } from "../src/agent/builtin/approval-wait.ts";
import { decidedName, relativeName } from "../src/agent/builtin/workspace-names.ts";
import { builtinExecutor, ruledWorkspaceTools, storedOutcome } from "../src/agent/builtin/workspace-rules.ts";
import { builtinTools } from "../src/agent/builtin/tools.ts";
import { workspaceTool } from "../src/agent/builtin/workspace-tools.ts";
import { hostEnv } from "../src/agent/cli-kernel.ts";
import { decidedOf, identity } from "../src/agent/path-identity.ts";
import { DIR_LINK, symlinkOrSkip } from "./support/link-or-skip.ts";
import { Catalogue, ZERO_USAGE } from "../src/agent/catalogue/catalogue.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { type Explained, providerPermissions } from "../src/agent/permissions.ts";
import { portableNowOf, remember } from "../src/agent/remember.ts";
import { NO_FILE } from "../src/agent/trust.ts";
import { RuleStore } from "../src/agent/rule-store.ts";
import { LayeredRules, type RuleSource } from "../src/agent/rules.ts";
import { cataloguePricing, type ToolCall, type ToolExecutor } from "../src/agent/runtime-deps.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { fixedGateway } from "../src/secrets/gateway.ts";
import { makeRuntime, META, PEOPLE } from "./support/runtime-doubles.ts";
import { virtualFs } from "./support/virtual-fs.ts";
import { holdFolderClock } from "./support/folder-clock.ts";

// The rule folders' clock stands still in each test (#983, `holdFolderClock`): a decision on the
// workspace's real paths never fails closed as late because a folder's resolution missed its
// 100 ms wait under load.
holdFolderClock();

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

/** No host path in `text`: the test dir as given or as the OS resolves it (`realpathSync.native`), raw or JSON-escaped. */
function expectNoLeak(text: string): void {
  for (const d of new Set([dir, realpathSync.native(dir)].flatMap((x) => [x, x.replaceAll("\\", "/")]))) {
    expect(text).not.toContain(d);
    expect(text).not.toContain(JSON.stringify(d).slice(1, -1));
  }
}

/** A built-in session whose model makes `calls` in one turn (or answers `replies`), its tools built as `wiring.ts` builds them. */
async function builtinRun(rules: Rule[] | RuleSource, calls: Array<[string, string, unknown]>, replies?: ModelResult[], setup?: (ws: string) => void) {
  const client = scripted(replies ?? [result(calls), result([])]);
  const permissions = providerPermissions({ rules: Array.isArray(rules) ? source(rules) : rules, dirOf: () => proj });
  const ruleStore = new RuleStore(control.db);
  const audit = { append: () => {} } as unknown as Audit;
  let approvals: AgentApprovals | undefined;
  const late: { h?: ReturnType<typeof makeRuntime> } = {};
  const withdrawn: string[] = [];
  const withdraw = (id: string) => {
    withdrawn.push(id);
    late.h!.runtime.withdrawApproval(id);
  };
  const tools = builtinExecutor({ finPath: "/x", permissions, approvals: () => approvals, store, key: KEY, withdraw, now: () => clock.now(), slice: 40 });
  const h = makeRuntime({ store, control }, BuiltinAdapter({ catalogue: CATALOGUE, finPath: "/x", gateway: fixedGateway(() => client) }), {
    clock,
    tools: { builtin: tools },
    pricing: cataloguePricing(CATALOGUE),
    environment: {
      prepare: async (s) => {
        const ws = workspaceOf(s);
        mkdirSync(join(ws, "sub"), { recursive: true });
        writeFileSync(join(ws, "a.key"), SECRET);
        writeFileSync(join(ws, "sub", "a.key"), SECRET);
        writeFileSync(join(ws, "notes.txt"), "plain notes");
        for (let i = 1; i <= 6; i++) writeFileSync(join(ws, `f${i}.txt`), `file ${i}`);
        setup?.(ws);
        return { system: "You are the editor.", cwd: ws, env: { FIN_SESSION: s.id } };
      },
    },
  });
  late.h = h;
  approvals = new AgentApprovals({
    control,
    store,
    clock,
    opened: (s, a, node) => h.runtime.approvalOpened(s, a, node),
    approve: (id, d, by) => h.runtime.approve(id, d, {}, by),
    remember: (a, d, scope, by, now) => remember({ ruleStore, sessions: store, dirOf: () => proj, audit, clock }, a, d, scope, by, now),
    portableNow: (a, scope) => portableNowOf({ ruleStore, sessions: store, dirOf: () => proj, audit, clock }, a, scope),
  });
  cleanups.push(() => h.runtime.close());
  await h.runtime.boot();
  const { session: s } = await Effect.runPromise(h.runtime.start({ projectId: "P1", harness: "builtin", model: "acme-closed/big", prompt: "go" }, PEOPLE, META));
  const done = () => until(() => store.get(s.id)!.status === "idle" && store.nodes(s.id).some((n) => n.kind === "assistantMessage"), "idle");
  const results = () => store.nodes(s.id).filter((n) => n.kind === "toolResult").map((n) => n.payload as { ok: boolean; output: Record<string, unknown> });
  return { s, client, approvals: approvals!, permissions, runtime: h.runtime, ruleStore, withdrawn, done, results };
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
    expectNoLeak(JSON.stringify(r));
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
    expectNoLeak(JSON.stringify(r));
  });

  async function askedWrite(decision: "allow" | "deny") {
    const h = await builtinRun([rule("drafts", "ask", "tool:Write(drafts/*)")], [["c1", "workspace_write", { path: "drafts/cut.md", content: "the cut" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    expect(card).toMatchObject({ kind: "provider", status: "open", subject: { rpc: "provider.request", rule: "drafts", layer: "local", args: { path: "./drafts/cut.md", content: "the cut" } } });
    // The card names the path workspace-relative: no host path reaches the session (spec §9.1).
    expect(card.subject).toMatchObject({ command: "tool:workspace_write(./drafts/cut.md)" });
    expectNoLeak(JSON.stringify(card.subject));
    expectNoLeak(JSON.stringify(store.nodes(h.s.id).filter((n) => n.kind === "approval")));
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
  test("more asked reads than a session's approval waits: every card is waited on, no allow is lost", async () => {
    const calls = [1, 2, 3, 4, 5, 6].map((i): [string, string, unknown] => [`c${i}`, "workspace_read", { path: `f${i}.txt` }]);
    const h = await builtinRun([rule("txt", "ask", "tool:Read(*.txt)")], calls);
    await until(() => store.approvals(h.s.id).length === 6, "six cards");
    // The 5th and 6th meet the wait cap (`MAX_WAITS_PER_SESSION`): they wait on, never denied.
    await new Promise((r) => setTimeout(r, 400));
    expect(h.results()).toHaveLength(0);
    for (const a of [...store.approvals(h.s.id)].reverse()) await Effect.runPromise(h.approvals.answer(a.id, "allow", PERSON));
    await h.done();
    expect(h.results().map((r) => r.ok)).toEqual([true, true, true, true, true, true]);
    for (const a of store.approvals(h.s.id)) expect(store.approval(a.id)).toMatchObject({ status: "answered", decision: "allow", consumedAt: expect.any(Number) });
  });

  test("an asked call whose card expires is APPROVAL_DENIED and never runs", async () => {
    const h = await builtinRun([rule("drafts", "ask", "tool:Write(drafts/*)")], [["c1", "workspace_write", { path: "drafts/cut.md", content: "x" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    clock.advance(card.expiresAt - clock.now());
    // No sweep: the call that saw its card expire expires the row, and the session leaves `waitingApproval`.
    await until(() => h.results().length === 1, "the call's result");
    expect(store.approval(card.id)!.status).toBe("expired");
    expect(store.get(h.s.id)!.status).not.toBe("waitingApproval");
    await h.done();
    expect(existsSync(join(workspaceOf(h.s), "drafts", "cut.md"))).toBe(false);
    expect(h.results()[0]).toMatchObject({ ok: false, output: { exit: 7, error: { code: "APPROVAL_DENIED", details: { decision: "expired" } } } });
  });

  test("an interrupt while the card waits closes the card and the call never runs", async () => {
    const h = await builtinRun([rule("drafts", "ask", "tool:Write(drafts/*)")], [["c1", "workspace_write", { path: "drafts/cut.md", content: "x" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    await Effect.runPromise(h.runtime.interrupt(h.s.id, PERSON));
    // The run's close expired the card (`session.ts`), not the call's withdraw.
    expect(store.approval(card.id)!.status).toBe("expired");
    await until(() => resultOf(h.s, "c1") !== undefined, "the call's result");
    // Withdrawing it too is harmless (only an open row changes): the row stays the close's.
    expect(store.approval(card.id)!.status).toBe("expired");
    // The interrupt's own result for the call (the instance no longer hears the wrapper's, which
    // is `SESSION_INTERRUPTED` too: the unit test below).
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: false, code: "SESSION_INTERRUPTED", synthetic: true });
    expect(existsSync(join(workspaceOf(h.s), "drafts", "cut.md"))).toBe(false);
  });

  test("a card answered with remember lifts the next identical call", async () => {
    const ruleStore = new RuleStore(control.db);
    ruleStore.add({ id: "txt", effect: "ask", command: "tool:Read(*.txt)", source: "test", createdAt: 0 });
    const rules = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj });
    const read = (id: string) => result([[id, "workspace_read", { path: "f1.txt" }]]);
    const h = await builtinRun(rules, [], [read("c1"), read("c2"), result([])]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    await Effect.runPromise(h.approvals.answer(store.approvals(h.s.id)[0]!.id, "allow", PERSON, "session"));
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: true });
    expect(resultOf(h.s, "c2")).toMatchObject({ ok: true });
    expect(store.approvals(h.s.id)).toHaveLength(1);
    // The remembered rule names the path the rules decided on (what lifts), the card the relative one.
    const remembered = ruleStore.applicable("P1", h.s.id).find((r) => r.effect === "allow")!;
    // On Windows the rules spell it with `/` (`path-rules.ts` `targetOf`, #485).
    const decided = join(realpathSync.native(workspaceOf(h.s)), "f1.txt");
    expect(remembered.command).toBe(`tool:workspace_read(${process.platform === "win32" ? decided.replaceAll("\\", "/") : decided})`);
  });
  test("a workspace card offers session and project, its ${workspace} name, never projectLocal (#687 P4; #592 item 5)", async () => {
    const ruleStore = new RuleStore(control.db);
    ruleStore.add({ id: "txt", effect: "ask", command: "tool:Read(*.txt)", source: "test", createdAt: 0 });
    const rules = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj });
    const read = (id: string) => result([[id, "workspace_read", { path: "f1.txt" }]]);
    const h = await builtinRun(rules, [], [read("c1"), read("c2"), result([])]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    expect(card.subject).toMatchObject({ command: "tool:workspace_read(./f1.txt)", workspace: "real", portable: "tool:workspace_read(${workspace}/f1.txt)", rememberScopes: ["session", "project"] });
    // No host path, and no session id, in what the session can read of its card.
    expectNoLeak(JSON.stringify(card.subject));
    expect(JSON.stringify((card.subject as { portable: string }).portable)).not.toContain(h.s.id);
    const e = await Effect.runPromise(Effect.flip(h.approvals.answer(card.id, "allow", PERSON, "projectLocal")));
    expect(e).toMatchObject({ code: "INVALID_REQUEST", message: `approval ${card.id} names a file of this session's workspace: it can be remembered for session or project only, not projectLocal`, details: { field: "remember", reason: "workspaceCard", scope: "projectLocal" } });
    expect(store.approval(card.id)!.status).toBe("open");
    // `remember` refuses it too when called directly (the answer's check is not the only one).
    const deps = { ruleStore, sessions: store, dirOf: () => proj, audit: { append: () => {} } as unknown as Audit, clock };
    expect(() => remember(deps, card, "allow", "projectLocal", PERSON)).toThrow(expect.objectContaining({ details: expect.objectContaining({ reason: "workspaceCard" }) }));
    await Effect.runPromise(h.approvals.answer(card.id, "allow", PERSON, "session"));
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: true });
    expect(resultOf(h.s, "c2")).toMatchObject({ ok: true });
    expect(store.approvals(h.s.id)).toHaveLength(1);
  });

  test("remembered at project, a workspace card's answer lifts the same relative path in another session's workspace; not another tool's (#687 P4)", async () => {
    const ruleStore = new RuleStore(control.db);
    ruleStore.add({ id: "txt", effect: "ask", command: "tool:Read(*.txt)", source: "test", createdAt: 0 });
    ruleStore.trust("P1", NO_FILE, "console:owner", 1);
    const rules = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj });
    const read = (id: string) => result([[id, "workspace_read", { path: "f1.txt" }]]);
    const h = await builtinRun(rules, [], [read("c1"), result([])]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    await Effect.runPromise(h.approvals.answer(card.id, "allow", PERSON, "project"));
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: true });
    const file = JSON.parse(readFileSync(join(proj, "finisher.remembered.json"), "utf8")) as { portable: { command: string }[] };
    expect(file.portable.map((e) => e.command)).toEqual(["tool:workspace_read(${workspace}/f1.txt)"]);
    expectNoLeak(readFileSync(join(proj, "finisher.remembered.json"), "utf8"));
    // Another session of the project: its own f1.txt is lifted; a CLI Read of it is another tool's name.
    const other = { ...store.get(h.s.id)!, id: "OTHER" } as Session;
    mkdirSync(join(proj, "workspace", "OTHER"), { recursive: true });
    writeFileSync(join(proj, "workspace", "OTHER", "f1.txt"), "x");
    const at = join(proj, "workspace", "OTHER", "f1.txt");
    expect(await Effect.runPromise(h.permissions.explain(other, { tool: "workspace_read", input: { path: at } }))).toMatchObject({ decision: "allow" });
    expect(await Effect.runPromise(h.permissions.explain(other, { tool: "Read", input: { file_path: at } }))).toMatchObject({ decision: "ask", rule: "txt" });
    expect(await Effect.runPromise(h.permissions.explain(other, { tool: "workspace_read", input: { path: join(proj, "workspace", "OTHER", "f2.txt") } }))).toMatchObject({ decision: "ask", rule: "txt" });
  });

  test("a workspace card whose host path no rule can hold offers project alone, and the server refuses session as it lists: portableOnly, not notExact (#763)", async () => {
    // iCloud's folder name: a `~` no rule can hold, so only the `${workspace}` name is remembered.
    proj = join(dir, "com~apple~CloudDocs", "proj");
    const ruleStore = new RuleStore(control.db);
    ruleStore.add({ id: "txt", effect: "ask", command: "tool:Read(*.txt)", source: "test", createdAt: 0 });
    const rules = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj });
    const h = await builtinRun(rules, [], [result([["c1", "workspace_read", { path: "f1.txt" }]]), result([])]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    expect(card.subject).toMatchObject({ command: "tool:workspace_read(./f1.txt)", workspace: "real", portable: "tool:workspace_read(${workspace}/f1.txt)", rememberScopes: ["project"] });
    expect(scopesOf(card)).toEqual(["project"]);
    for (const scope of ["session", "projectLocal"] as const) {
      const e = await Effect.runPromise(Effect.flip(h.approvals.answer(card.id, "allow", PERSON, scope)));
      expect(e, scope).toMatchObject({ code: "INVALID_REQUEST", message: `approval ${card.id} names its file by a host path no rule can hold, only by its portable name: it can be remembered for project only, not ${scope}`, details: { field: "remember", reason: "portableOnly", scope } });
    }
    expect(store.approval(card.id)!.status).toBe("open");
    await Effect.runPromise(h.approvals.answer(card.id, "allow", PERSON, "project"));
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: true });
    const file = JSON.parse(readFileSync(join(proj, "finisher.remembered.json"), "utf8")) as { portable: { command: string }[] };
    expect(file.portable.map((e) => e.command)).toEqual(["tool:workspace_read(${workspace}/f1.txt)"]);
  });

  test("other cards offer their scopes (a host path no project, #672); a card no rule could lift offers none (#592 item 5)", () => {
    const base = { tag: "provider.request", payload: { file_path: "/p/a.txt" }, rule: "r", layer: "local" as const };
    expect(subjectOf({ ...base, command: "tool:Read(/p/a.txt)" }).rememberScopes).toEqual(["session", "projectLocal"]);
    expect(subjectOf({ ...base, command: "tool:Read(a.txt)" }).rememberScopes).toEqual(["session", "projectLocal", "project"]);
    expect(subjectOf({ ...base, command: "tool:Read(/p/a.txt)", remember: false }).rememberScopes).toEqual([]);
    expect(subjectOf({ ...base, command: "tool:workspace_read(./a.txt)", workspace: "given" })).toMatchObject({ workspace: "given", rememberScopes: ["session"] });
    // An older stored card (no `rememberScopes`) is judged by what the server wrote.
    expect(scopesOf({ subject: { command: "tool:workspace_read(./a.txt)", workspace: "real" } })).toEqual(["session"]);
    // A workspace card with its ${workspace} name (#687 P4); a `given` card stays session-only whatever it carries.
    expect(scopesOf({ subject: { command: "tool:workspace_read(./a.txt)", workspace: "real", portable: "tool:workspace_read(${workspace}/a.txt)" } })).toEqual(["session", "project"]);
    expect(scopesOf({ subject: { command: "tool:workspace_read(./a.txt)", workspace: "given", portable: "tool:workspace_read(${workspace}/a.txt)" } })).toEqual(["session"]);
    expect(scopesOf({ subject: { command: "tool:Read(/p/a.txt)" } })).toEqual(["session", "projectLocal"]);
  });

  test("a path meets the rules as the tool opens it: backslashes and `.` segments are no way around them", async () => {
    const rules = [rule("subkeys", "deny", "tool:Read(sub/*.key)"), rule("akey", "deny", "tool:Read(a.key)"), rule("subwrites", "deny", "tool:Write(sub/*)")];
    const calls: Array<[string, string, unknown]> = [
      ["c1", "workspace_read", { path: "sub\\a.key" }],
      ["c2", "workspace_read", { path: ".\\a.key" }],
      ["c3", "workspace_read", { path: "./sub//a.key" }],
      ["c4", "workspace_write", { path: "sub\\x.key", content: "x" }],
      ["c5", "workspace_write", { path: ".\\sub\\y.key", content: "y" }],
    ];
    const h = await builtinRun(rules, calls);
    await h.done();
    for (const c of ["c1", "c2", "c3", "c4", "c5"]) expect(resultOf(h.s, c), c).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED" } } });
    expect(JSON.stringify(h.results())).not.toContain(SECRET);
    expect(existsSync(join(workspaceOf(h.s), "sub", "x.key"))).toBe(false);
    expect(existsSync(join(workspaceOf(h.s), "sub", "y.key"))).toBe(false);
  });

  test("a listing spelled with a backslash meets a folder's rule", async () => {
    const h = await builtinRun([rule("sub", "deny", "tool:Read(sub/*)")], [["c1", "workspace_list", { path: "sub\\" }], ["c2", "workspace_list", { path: ".\\sub" }]]);
    await h.done();
    for (const c of ["c1", "c2"]) expect(resultOf(h.s, c), c).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED", details: { rule: "sub" } } } });
  });

  test("a path the tool refuses (absolute, `..`) is PATH_NOT_ALLOWED before any rule or card", async () => {
    const h = await builtinRun([rule("etc", "ask", "tool:Read(/etc/*)"), rule("all", "ask", "tool:Write(*)")], [["c1", "workspace_read", { path: "/etc/hosts" }], ["c2", "workspace_write", { path: "../x", content: "x" }], ["c3", "workspace_list", { path: "sub/../.." }]]);
    await h.done();
    for (const c of ["c1", "c2", "c3"]) expect(resultOf(h.s, c), c).toMatchObject({ ok: false, output: { code: "PATH_NOT_ALLOWED" } });
    expect(store.approvals(h.s.id)).toHaveLength(0);
  });

  test("identical parallel calls share one card, and its allow runs both", async () => {
    const h = await builtinRun([rule("txt", "ask", "tool:Read(*.txt)")], [["c1", "workspace_read", { path: "f1.txt" }], ["c2", "workspace_read", { path: "./f1.txt" }]]);
    await until(() => store.approvals(h.s.id).length === 1 && store.nodes(h.s.id).filter((n) => n.kind === "toolCall").length === 2, "the card");
    await new Promise((r) => setTimeout(r, 120));
    expect(store.approvals(h.s.id)).toHaveLength(1);
    await Effect.runPromise(h.approvals.answer(store.approvals(h.s.id)[0]!.id, "allow", PERSON));
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: true });
    expect(resultOf(h.s, "c2")).toMatchObject({ ok: true });
  });

  test("a remembered allow is exact: another file, or a write of the same file, still asks", async () => {
    const ruleStore = new RuleStore(control.db);
    ruleStore.add({ id: "txtReads", effect: "ask", command: "tool:Read(*.txt)", source: "test", createdAt: 0 });
    ruleStore.add({ id: "txtWrites", effect: "ask", command: "tool:Write(*.txt)", source: "test", createdAt: 0 });
    const rules = new LayeredRules({ serverData: dir, store: ruleStore, roles: new Map(), dirOf: () => proj });
    const turn = (id: string, tool: string, input: unknown) => result([[id, tool, input]]);
    const h = await builtinRun(rules, [], [
      turn("c1", "workspace_read", { path: "f1.txt" }),
      turn("c2", "workspace_read", { path: "f2.txt" }),
      turn("c3", "workspace_write", { path: "f1.txt", content: "new", mode: "overwrite" }),
      turn("c4", "workspace_read", { path: "f1.txt" }),
      result([]),
    ]);
    const answerNext = async (n: number, remember?: "session") => {
      await until(() => store.approvals(h.s.id).length === n, `card ${n}`);
      const open = store.approvals(h.s.id).find((a) => a.status === "open")!;
      await Effect.runPromise(h.approvals.answer(open.id, "allow", PERSON, remember));
    };
    await answerNext(1, "session");
    await answerNext(2);
    await answerNext(3);
    await h.done();
    // c1 remembered f1.txt's read: f2.txt's read and f1.txt's write each asked; c4 was lifted.
    expect(store.approvals(h.s.id).map((a) => (a.subject as { command: string }).command).sort()).toEqual(["tool:workspace_read(./f1.txt)", "tool:workspace_read(./f2.txt)", "tool:workspace_write(./f1.txt)"]);
    for (const c of ["c1", "c2", "c3", "c4"]) expect(resultOf(h.s, c), c).toMatchObject({ ok: true });
  });
  test("the rules, the card and the tool see one input: a decoy file_path or notebook_path changes nothing", async () => {
    const rules = [rule("keyWrites", "deny", "tool:Write(*.key)"), rule("keyReads", "deny", "tool:Read(*.key)"), rule("sub", "deny", "tool:Read(sub/*)")];
    const calls: Array<[string, string, unknown]> = [
      ["c1", "workspace_write", { path: "secret.key", file_path: "notes.txt", content: "x" }],
      ["c2", "workspace_write", { path: "secret2.key", notebook_path: "notes.txt", content: "x" }],
      ["c3", "workspace_read", { path: "a.key", file_path: "notes.txt" }],
      ["c4", "workspace_read", { path: "a.key", notebook_path: "notes.txt" }],
      ["c5", "workspace_list", { path: "sub", file_path: "notes.txt" }],
      ["c6", "workspace_list", { path: "sub", notebook_path: "notes.txt" }],
    ];
    const h = await builtinRun(rules, calls);
    await h.done();
    for (const c of ["c1", "c2", "c3", "c4", "c5", "c6"]) expect(resultOf(h.s, c), c).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED" } } });
    expect(existsSync(join(workspaceOf(h.s), "secret.key"))).toBe(false);
    expect(existsSync(join(workspaceOf(h.s), "secret2.key"))).toBe(false);
    expect(JSON.stringify(h.results())).not.toContain(SECRET);
  });

  test("an asked call's card names the file the tool opens, never a decoy field", async () => {
    const h = await builtinRun([rule("keyWrites", "ask", "tool:Write(*.key)")], [["c1", "workspace_write", { path: "s.key", file_path: "notes.txt", content: "x" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    expect(card.subject).toMatchObject({ command: "tool:workspace_write(./s.key)", args: { path: "./s.key", content: "x" } });
    expect(JSON.stringify(card.subject)).not.toContain("file_path");
    await Effect.runPromise(h.approvals.answer(card.id, "deny", PERSON));
    await h.done();
    expect(existsSync(join(workspaceOf(h.s), "s.key"))).toBe(false);
  });

  test("a path with leading or trailing white space is PATH_NOT_ALLOWED: the rules would trim what the tool opens", async () => {
    const spellings = ["a.key ", " a.key", "a.key\u00a0", "a.key\t", "sub /a.key", "sub/ a.key"];
    const h = await builtinRun([], spellings.map((path, i): [string, string, unknown] => [`c${i}`, "workspace_read", { path }]));
    await h.done();
    spellings.forEach((path, i) => expect(resultOf(h.s, `c${i}`), JSON.stringify(path)).toMatchObject({ ok: false, output: { code: "PATH_NOT_ALLOWED", details: { reason: "whitespace" } } }));
    expect(store.approvals(h.s.id)).toHaveLength(0);
  });
  test("a leading ~ is a folder of the workspace, as the tool opens it, never the home: the rules see the same", async () => {
    const spellings = ["~/x.txt", "./~/x.txt", "~\\x.txt", ".\\~\\x.txt"];
    const calls: Array<[string, string, unknown]> = [
      ...spellings.map((path, i): [string, string, unknown] => [`w${i}`, "workspace_write", { path, content: "x" }]),
      ...spellings.map((path, i): [string, string, unknown] => [`r${i}`, "workspace_read", { path }]),
      ["l0", "workspace_list", { path: "~" }],
      ["l1", "workspace_list", { path: ".\\~" }],
    ];
    const h = await builtinRun([rule("writes", "deny", "tool:Write(./*)"), rule("reads", "deny", "tool:Read(./*)")], calls);
    await h.done();
    for (const c of calls.map(([id]) => id)) expect(resultOf(h.s, c), c).toMatchObject({ ok: false, output: { error: { code: "RULE_DENIED" } } });
    expect(existsSync(join(workspaceOf(h.s), "~"))).toBe(false);
  });

  test("a leading ~ under an ask rule opens a card naming the workspace's folder", async () => {
    const h = await builtinRun([rule("tilde", "ask", "tool:Read(./~/*)")], [["c1", "workspace_read", { path: "~/x.txt" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const card = store.approvals(h.s.id)[0]!;
    expect(card.subject).toMatchObject({ command: "tool:workspace_read(./~/x.txt)", args: { path: "./~/x.txt" } });
    await Effect.runPromise(h.approvals.answer(card.id, "deny", PERSON));
    await h.done();
  });
  test("workspace_list with a null path lists the workspace, as the tool always did", async () => {
    const h = await builtinRun([], [["c1", "workspace_list", { path: null }]]);
    await h.done();
    expect(resultOf(h.s, "c1")).toMatchObject({ ok: true });
    expect(JSON.stringify(resultOf(h.s, "c1"))).toContain("notes.txt");
  });
});

describe("decided again after a card's allow (#589 gap 3)", () => {
  test("a deny rule added while the card waits wins: the allowed call is RULE_DENIED and never runs", async () => {
    const rules = [rule("drafts", "ask", "tool:Write(drafts/*)")];
    const h = await builtinRun(rules, [["c1", "workspace_write", { path: "drafts/cut.md", content: "the cut" }]]);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    rules.push(rule("nodrafts", "deny", "tool:Write(drafts/*)"));
    await Effect.runPromise(h.approvals.answer(store.approvals(h.s.id)[0]!.id, "allow", PERSON));
    await h.done();
    expect(h.results()[0]).toMatchObject({ ok: false, output: { exit: 7, error: { code: "RULE_DENIED", details: { rule: "nodrafts", layer: "local" } } } });
    expect(existsSync(join(workspaceOf(h.s), "drafts", "cut.md"))).toBe(false);
  });

  test("a link retargeted while the card waits is refused, retryable, and the retry's card names the file it reaches now", async () => {
    const setup = (ws: string) => {
      for (const d of ["docs", "keys"]) {
        mkdirSync(join(ws, d));
        writeFileSync(join(ws, d, "x.txt"), `${d} text`);
      }
      symlinkSync(join(ws, "docs"), join(ws, "l"), DIR_LINK);
    };
    const read = (id: string) => result([[id, "workspace_read", { path: "l/x.txt" }]]);
    const h = await builtinRun([rule("txt", "ask", "tool:Read(*.txt)")], [], [read("c1"), read("c2"), result([])], setup);
    await until(() => store.approvals(h.s.id).length === 1, "the card");
    const first = store.approvals(h.s.id)[0]!;
    expect(first.subject).toMatchObject({ command: "tool:workspace_read(./docs/x.txt)" });
    const ws = workspaceOf(h.s);
    unlinkSync(join(ws, "l"));
    symlinkSync(join(ws, "keys"), join(ws, "l"), DIR_LINK);
    await Effect.runPromise(h.approvals.answer(first.id, "allow", PERSON));
    // The retry asks about the file the link reaches now.
    await until(() => store.approvals(h.s.id).length === 2, "the retry's card");
    const r1 = resultOf(h.s, "c1")!;
    expect(r1).toMatchObject({ ok: false, output: { error: { code: "CONFLICT", details: { reason: "targetMoved" }, fix: expect.stringMatching(/retry/i) } } });
    expect(JSON.stringify(r1)).not.toMatch(/do not retry/i);
    expect(JSON.stringify(r1)).not.toContain("keys text");
    expectNoLeak(JSON.stringify(r1));
    const second = store.approvals(h.s.id).find((a) => a.id !== first.id)!;
    expect(second.subject).toMatchObject({ command: "tool:workspace_read(./keys/x.txt)" });
    await Effect.runPromise(h.approvals.answer(second.id, "allow", PERSON));
    await h.done();
    expect(JSON.stringify(resultOf(h.s, "c2"))).toContain("keys text");
  });
});

describe("ruledWorkspaceTools waiting on a card", () => {
  const S = { id: "S1", projectId: "P1", mode: "draft", role: "editor" } as unknown as Session;
  const CALL: ToolCall = { sessionId: "S1", projectId: "P1", runId: "R1", callId: "C1", providerId: "p1", tool: "workspace_read", input: { path: "f.txt" }, cwd: "/w", env: {} };
  const LIMIT = () => finError("APPROVAL_LIMIT", "too many", { limit: 4, scope: "session" }, "wait");

  function rig(o: { wait?: () => Effect.Effect<WaitOutcome, FinError>; ask?: () => Effect.Effect<undefined | { id: string; approval: Approval; reused: boolean }, FinError>; status?: () => WaitOutcome; session?: Session; platform?: NodeJS.Platform; command?: string; first?: Partial<Explained>; again?: Partial<Explained> }) {
    const ran: ToolCall[] = [];
    const withdrawn: string[] = [];
    const subjects: unknown[] = [];
    let explained = 0;
    const exec: ToolExecutor = { run: async (c) => (ran.push(c), { ok: true, output: {} }) };
    const ask = o.ask ?? (() => Effect.succeed({ id: "A1", approval: {} as Approval, reused: false }));
    const tools = ruledWorkspaceTools(exec, {
      permissions: {
        explain: () => {
          const first: Explained = { decision: "ask", reason: "rule", rule: "r", layer: "local", command: o.command ?? "tool:workspace_read(f.txt)", ...o.first };
          // The second decision (after the card's allow) is `again` over the first.
          return Effect.succeed(explained++ === 0 ? first : { ...first, ...o.again });
        },
      },
      approvals: () => ({ ask: (_s: Session, _k: string, subject: unknown) => (subjects.push(subject), ask()), wait: o.wait ?? (() => Effect.succeed("pending")) }),
      session: () => o.session ?? S,
      ...(o.platform === undefined ? {} : { platform: o.platform }),
      key: KEY,
      consume: () => {},
      withdraw: (id) => void withdrawn.push(id),
      status: o.status ?? (() => "pending"),
      slice: 10,
    });
    return { tools, ran, withdrawn, subjects };
  }

  test("a card the run's close finds expired by its time is withdrawn too, and the call is SESSION_INTERRUPTED (#592)", async () => {
    // Expired by its time while the run closed: its row is still open, so it is withdrawn now
    // (only an open row changes), not left to the hourly sweep.
    const r = rig({ wait: () => Effect.succeed("expired" as const), session: { ...S, status: "interrupted" } as unknown as Session });
    const out = await r.tools.run(CALL, new AbortController().signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "SESSION_INTERRUPTED" } } });
    expect(r.withdrawn).toEqual(["A1"]);
    expect(r.ran).toHaveLength(0);
  });

  test("on Windows a stream name (`:` in a segment) is PATH_NOT_ALLOWED before any rule; elsewhere `:` is a plain name (#592)", async () => {
    for (const path of ["x.key::$DATA", "sub::$INDEX_ALLOCATION/x.txt", "ab:c", "d/e:f.txt"]) {
      const r = rig({ platform: "win32", wait: () => Effect.succeed("allow" as const) });
      await expect(r.tools.run({ ...CALL, input: { path } }, new AbortController().signal)).rejects.toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "stream" } });
      expect(r.subjects).toHaveLength(0);
    }
    const posix = rig({ platform: "linux", wait: () => Effect.succeed("allow" as const) });
    expect(await posix.tools.run({ ...CALL, input: { path: "12:30.txt" } }, new AbortController().signal)).toMatchObject({ ok: true });
  });

  test("the card is named by the injected platform: a Windows decided name is relative to the workspace on any host (#592)", async () => {
    // The decision's own resolved workspace (`Explained.workspace`, #530 review): the card never resolves one.
    const r = rig({ platform: "win32", command: "tool:workspace_read(C:/w/S1/f.txt)", first: { workspace: "C:\\w\\S1" }, wait: () => Effect.succeed("allow" as const) });
    await r.tools.run({ ...CALL, cwd: "C:\\w\\given" }, new AbortController().signal);
    expect(r.subjects[0]).toMatchObject({ command: "tool:workspace_read(./f.txt)", workspace: "real" });
    // Without it (a decision whose workspace did not resolve), only the configured spelling names it.
    const g = rig({ platform: "win32", command: "tool:workspace_read(C:/w/S1/f.txt)", wait: () => Effect.succeed("allow" as const) });
    await g.tools.run({ ...CALL, cwd: "C:\\w\\S1" }, new AbortController().signal);
    expect(g.subjects[0]).toMatchObject({ command: "tool:workspace_read(./f.txt)", workspace: "given" });
  });

  test("an abort during the wait is SESSION_INTERRUPTED: the card is withdrawn and the call never runs", async () => {
    const r = rig({ wait: () => Effect.promise(() => new Promise<WaitOutcome>((res) => setTimeout(() => res("pending"), 10))) });
    const ac = new AbortController();
    setTimeout(() => ac.abort(), 30);
    const out = await r.tools.run(CALL, ac.signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "SESSION_INTERRUPTED" } } });
    expect(r.withdrawn).toEqual(["A1"]);
    expect(r.ran).toHaveLength(0);
  });

  test("past the session's wait cap the card itself is looked at: its allow still runs the call", async () => {
    let n = 0;
    const r = rig({ wait: () => Effect.fail(LIMIT()), status: () => (++n < 3 ? "pending" : "allow") });
    const out = await r.tools.run(CALL, new AbortController().signal);
    expect(out).toMatchObject({ ok: true });
    expect(r.ran).toHaveLength(1);
    expect(r.withdrawn).toEqual([]);
  });

  test("decided again after the allow (#589 gap 3): the same file runs, bound to what the decision resolved", async () => {
    const r = rig({ wait: () => Effect.succeed("allow" as const), again: { opened: [{ path: "/w/f.txt", id: "1:2" }] } });
    expect(await r.tools.run(CALL, new AbortController().signal)).toMatchObject({ ok: true });
    expect(r.ran).toEqual([expect.objectContaining({ tool: "workspace_read", opened: { path: "/w/f.txt", id: "1:2" } })]);
    // A fresh allow runs too.
    const allowed = rig({ wait: () => Effect.succeed("allow" as const), again: { decision: "allow", reason: "sandbox" } });
    expect(await allowed.tools.run(CALL, new AbortController().signal)).toMatchObject({ ok: true });
  });

  test("decided again: a deny is RULE_DENIED, another file is targetMoved, a late decision is decisionLate; none runs", async () => {
    const cases: Array<[Partial<Explained>, object]> = [
      [{ decision: "deny", rule: "late-deny" }, { exit: 7, error: { code: "RULE_DENIED", details: { rule: "late-deny" } } }],
      [{ command: "tool:workspace_read(g.txt)" }, { error: { code: "CONFLICT", details: { reason: "targetMoved" } } }],
      [{ decision: "deny", late: { what: "path" } }, { error: { code: "CONFLICT", details: { reason: "decisionLate", late: "path" } } }],
      [{ late: { what: "pathWorker" } }, { error: { code: "CONFLICT", details: { reason: "decisionLate", late: "pathWorker" } } }],
      // What was late is named for the person, by the rule's id, never by its folder (a host path).
      [{ late: { what: "ruleFolder", rule: "r9", folder: "/mnt/offline/keys" } }, { error: { code: "CONFLICT", details: { reason: "decisionLate", late: "ruleFolder", rule: "r9" }, fix: expect.stringMatching(/rule r9.*mount/) } }],
    ];
    for (const [again, error] of cases) {
      const r = rig({ wait: () => Effect.succeed("allow" as const), again });
      const out = await r.tools.run(CALL, new AbortController().signal);
      expect(out, JSON.stringify(again)).toMatchObject({ ok: false, output: error });
      if (again.decision !== "deny" || again.late !== undefined) expect(JSON.stringify(out)).not.toMatch(/do not retry/i);
      expect(JSON.stringify(out)).not.toContain("/mnt/offline");
      expect(r.ran).toHaveLength(0);
    }
  });

  test("the first decision (#676): a deny only for want of time is a retryable decisionLate; a certain deny stays RULE_DENIED; no card, nothing runs", async () => {
    const cases: Array<[Partial<Explained>, object]> = [
      [{ decision: "deny", reason: "rule", rule: "keys", late: { what: "path" } }, { error: { code: "CONFLICT", details: { reason: "decisionLate", late: "path" } } }],
      [{ decision: "deny", reason: "mode", late: { what: "pathWorker" } }, { error: { code: "CONFLICT", details: { reason: "decisionLate", late: "pathWorker" } } }],
      // What was late is named by the rule's id, never by its folder (a host path).
      [{ decision: "deny", reason: "rule", rule: "r9", late: { what: "ruleFolder", rule: "r9", folder: "/mnt/offline/keys" } }, { error: { code: "CONFLICT", details: { reason: "decisionLate", late: "ruleFolder", rule: "r9" }, fix: expect.stringMatching(/rule r9.*mount/) } }],
      // A deny a rule matched for certain carries no `late` (`permissions.ts` drops it even while
      // something else was late): it stays the do-not-retry RULE_DENIED.
      [{ decision: "deny", reason: "rule", rule: "keys", layer: "local" }, { exit: 7, error: { code: "RULE_DENIED", details: { rule: "keys" }, fix: expect.stringMatching(/do not retry/i) } }],
    ];
    for (const [first, error] of cases) {
      const r = rig({ wait: () => Effect.succeed("allow" as const), first });
      const out = await r.tools.run(CALL, new AbortController().signal);
      expect(out, JSON.stringify(first)).toMatchObject({ ok: false, output: error });
      if (first.late !== undefined) {
        expect(JSON.stringify(out)).not.toMatch(/do not retry/i);
        expect((out.output as { exit: number }).exit).not.toBe(7);
        expect(JSON.stringify(out)).not.toMatch(/decided again/);
      }
      expect(JSON.stringify(out)).not.toContain("/mnt/offline");
      expect(r.subjects).toHaveLength(0);
      expect(r.ran).toHaveLength(0);
    }
  });

  test("a wait that fails for good withdraws its card, and the answer says the call may be retried", async () => {
    const r = rig({ wait: () => Effect.fail(finError("INTERNAL", "boom", {})) });
    const out = await r.tools.run(CALL, new AbortController().signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "INTERNAL", fix: expect.stringMatching(/retry/i) } } });
    expect(JSON.stringify(out)).not.toMatch(/do not retry/i);
    expect(r.withdrawn).toEqual(["A1"]);
    expect(r.ran).toHaveLength(0);
  });

  test("a card that cannot be opened (APPROVAL_LIMIT) is no do-not-retry denial", async () => {
    const r = rig({ ask: () => Effect.fail(LIMIT()) });
    const out = await r.tools.run(CALL, new AbortController().signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "APPROVAL_LIMIT", fix: expect.stringMatching(/retry/i) } } });
    expect(JSON.stringify(out)).not.toMatch(/do not retry/i);
    expect(r.ran).toHaveLength(0);
  });
  test("identical calls share a card: one call's failed wait leaves it to the other", async () => {
    let n = 0;
    let inWait: () => void = () => {};
    const waiting = new Promise<void>((r) => (inWait = r));
    const r = rig({
      ask: () => Effect.succeed({ id: "A1", approval: {} as Approval, reused: n > 0 }),
      wait: () => {
        if (n++ === 0) {
          inWait();
          return Effect.promise(() => new Promise<WaitOutcome>((res) => setTimeout(() => res("allow"), 50)));
        }
        return Effect.fail(finError("INTERNAL", "boom", {}));
      },
    });
    const second = r.tools.run(CALL, new AbortController().signal);
    await waiting;
    const first = await r.tools.run(CALL, new AbortController().signal);
    expect(first).toMatchObject({ ok: false, output: { error: { code: "INTERNAL" } } });
    expect(await second).toMatchObject({ ok: true });
    expect(r.withdrawn).toEqual([]);
  });

  test("rules that cannot be read are an error the call may be retried after", async () => {
    const ran: ToolCall[] = [];
    const tools = ruledWorkspaceTools({ run: async (c) => (ran.push(c), { ok: true, output: {} }) }, {
      permissions: { explain: () => Effect.fail(finError("INTERNAL", "rules unreadable", {})) },
      approvals: () => undefined,
      session: () => S,
      key: KEY,
      consume: () => {},
      withdraw: () => {},
      status: () => "pending",
    });
    const out = await tools.run(CALL, new AbortController().signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "INTERNAL", fix: expect.stringMatching(/retry/i) } } });
    expect(JSON.stringify(out)).not.toMatch(/do not retry/i);
    expect(ran).toHaveLength(0);
  });

  test("a card past its expiresAt reads as expired", () => {
    expect(storedOutcome({ status: "open", expiresAt: 100 }, 100)).toBe("expired");
    expect(storedOutcome({ status: "open", expiresAt: 100 }, 99)).toBe("pending");
    expect(storedOutcome({ status: "answered", decision: "allow", expiresAt: 100 }, 200)).toBe("allow");
    expect(storedOutcome(undefined, 0)).toBe("expired");
  });

  test("a fin call past the session's wait cap looks at its card too: its allow runs the call again", async () => {
    const runs: ToolCall[] = [];
    const pending = { ok: false, output: { exit: 8, stdout: { error: { code: "APPROVAL_PENDING", details: { approval: "A1" } } } } };
    const fin: ToolExecutor = { run: async (c) => (runs.push(c), runs.length === 1 ? pending : { ok: true, output: { exit: 0 } }) };
    let n = 0;
    const tool = waitingOnApprovals(fin, () => ({ wait: () => Effect.fail(LIMIT()) }), 10, { status: () => (++n < 3 ? "pending" : "allow") });
    const out = await tool.run({ ...CALL, tool: "fin", input: { argv: ["checkpoint"] } }, new AbortController().signal);
    expect(out).toMatchObject({ ok: true });
    expect(runs).toHaveLength(2);
  });
  test("an abort that finds its card expired is SESSION_INTERRUPTED; the withdraw is harmless (only an open row changes)", async () => {
    const ac = new AbortController();
    const r = rig({
      wait: () => Effect.sync(() => {
        ac.abort();
        return "expired" as const;
      }),
      status: () => "expired",
    });
    const out = await r.tools.run(CALL, ac.signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "SESSION_INTERRUPTED" } } });
    expect(r.withdrawn).toEqual(["A1"]);
  });

  test("an INTERNAL error reaches the model by its code and a fixed message, never its text", async () => {
    const tools = ruledWorkspaceTools({ run: async () => ({ ok: true, output: {} }) }, {
      permissions: { explain: () => Effect.fail(finError("INTERNAL", "command rules cannot be read: ENOENT /srv/secret/place/rules.json", { path: "/srv/secret/place" })) },
      approvals: () => undefined,
      session: () => S,
      key: KEY,
      consume: () => {},
      withdraw: () => {},
      status: () => "pending",
    });
    const out = await tools.run(CALL, new AbortController().signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "INTERNAL" } } });
    expect(JSON.stringify(out)).not.toContain("/srv/secret");
  });

  test("an identical call still asking keeps the card: a sibling's failed wait does not withdraw it", async () => {
    let asks = 0;
    let waits = 0;
    const r = rig({
      ask: () => (asks++ === 0 ? Effect.succeed({ id: "A1", approval: {} as Approval, reused: false }) : Effect.promise(() => new Promise<{ id: string; approval: Approval; reused: boolean }>((res) => setTimeout(() => res({ id: "A1", approval: {} as Approval, reused: true }), 60)))),
      wait: () => (waits++ === 0 ? Effect.promise(() => new Promise<WaitOutcome>((res) => setTimeout(res, 10))).pipe(Effect.flatMap(() => Effect.fail(finError("INTERNAL", "boom", {})))) : Effect.succeed("allow" as const)),
    });
    const [first, second] = await Promise.all([r.tools.run(CALL, new AbortController().signal), r.tools.run(CALL, new AbortController().signal)]);
    expect(first).toMatchObject({ ok: false, output: { error: { code: "INTERNAL" } } });
    expect(second).toMatchObject({ ok: true });
    expect(r.withdrawn).toEqual([]);
  });
  test("an abort withdraws a card already past its expiresAt (its row is still open until then)", async () => {
    const ac = new AbortController();
    const r = rig({ wait: () => Effect.sync(() => (ac.abort(), "pending" as const)), status: () => "expired" });
    const out = await r.tools.run(CALL, ac.signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "SESSION_INTERRUPTED" } } });
    expect(r.withdrawn).toEqual(["A1"]);
  });

  test("on Windows a segment ending in `.` is PATH_NOT_ALLOWED: Win32 would open the name without it", async () => {
    const ran: ToolCall[] = [];
    const tools = (platform: NodeJS.Platform) =>
      ruledWorkspaceTools({ run: async (c) => (ran.push(c), { ok: true, output: {} }) }, {
        permissions: { explain: () => Effect.succeed({ decision: "allow" as const, reason: "sandbox" as const, command: "tool:workspace_read" }) },
        approvals: () => undefined,
        session: () => S,
        key: KEY,
        consume: () => {},
        withdraw: () => {},
        status: () => "pending",
        platform,
      });
    for (const path of ["x.key.", "sub./a.key", "sub/x.key..."]) {
      await expect(tools("win32").run({ ...CALL, input: { path } }, new AbortController().signal), path).rejects.toMatchObject({ code: "PATH_NOT_ALLOWED", details: { reason: "trailingDot" } });
    }
    expect(ran).toHaveLength(0);
    // A POSIX name may end in `.`.
    await expect(tools("linux").run({ ...CALL, input: { path: "x.key." } }, new AbortController().signal)).resolves.toMatchObject({ ok: true });
  });

  function pendingFin() {
    const runs: ToolCall[] = [];
    const pending = { ok: false, output: { exit: 8, stdout: { error: { code: "APPROVAL_PENDING", details: { approval: "A1" } } } } };
    const fin: ToolExecutor = { run: async (c) => (runs.push(c), runs.length === 1 ? pending : { ok: true, output: { exit: 0 } }) };
    return { fin, runs };
  }

  test("a fin call whose card expires on time expires its row and is APPROVAL_DENIED", async () => {
    const { fin, runs } = pendingFin();
    const withdrawn: string[] = [];
    const tool = waitingOnApprovals(fin, () => ({ wait: () => Effect.succeed("expired" as const) }), 10, { withdraw: (id) => void withdrawn.push(id) });
    const out = await tool.run({ ...CALL, tool: "fin", input: { argv: ["checkpoint"] } }, new AbortController().signal);
    expect(out).toMatchObject({ ok: false, output: { exit: 7, error: { code: "APPROVAL_DENIED", details: { decision: "expired" } } } });
    expect(withdrawn).toEqual(["A1"]);
    expect(runs).toHaveLength(1);
  });

  test("a fin call that sees its card expired after an abort is SESSION_INTERRUPTED", async () => {
    const { fin, runs } = pendingFin();
    const withdrawn: string[] = [];
    const ac = new AbortController();
    const tool = waitingOnApprovals(fin, () => ({ wait: () => Effect.sync(() => (ac.abort(), "expired" as const)) }), 10, { withdraw: (id) => void withdrawn.push(id) });
    const out = await tool.run({ ...CALL, tool: "fin", input: { argv: ["checkpoint"] } }, ac.signal);
    expect(out).toMatchObject({ ok: false, output: { error: { code: "SESSION_INTERRUPTED" } } });
    // Withdrawn as every expired card is (#592; only an open row changes).
    expect(withdrawn).toEqual(["A1"]);
    expect(runs).toHaveLength(1);
  });
});

describe("workspace card names", () => {
  test("on Windows a card name uses `/`, and the remembered rule the `/` spelling the rules decide on", () => {
    const ws = "C:\\Users\\RUNNER~1\\proj\\workspace\\S1";
    const slashed = ws.replaceAll("\\", "/");
    const decided = `tool:workspace_write(${slashed}/drafts/cut.md)`;
    expect(relativeName(decided, ws, ws, "win32")).toEqual({ command: "tool:workspace_write(./drafts/cut.md)", workspace: "real" });
    expect(decidedName("tool:workspace_write(./drafts/cut.md)", "real", ws, "win32", ws)).toBe(decided);
    // A `\`-spelled name (not what the rules give) names the same card.
    expect(relativeName(`tool:workspace_write(${ws}\\drafts\\cut.md)`, ws, ws, "win32")).toEqual({ command: "tool:workspace_write(./drafts/cut.md)", workspace: "real" });
    // The file system folds case: another spelling of the workspace still names the card.
    expect(relativeName(`tool:workspace_read(c:\\users\\runner~1\\PROJ\\workspace\\s1\\x.txt)`, ws, ws, "win32")).toEqual({ command: "tool:workspace_read(./x.txt)", workspace: "real" });
    expect(relativeName(`tool:workspace_read(${ws})`, ws, ws, "win32")).toEqual({ command: "tool:workspace_read(.)", workspace: "real" });
    expect(decidedName("tool:workspace_read(.)", "real", ws, "win32", ws)).toBe(`tool:workspace_read(${slashed})`);
    // Outside the workspace: no card name of it.
    expect(relativeName("tool:workspace_read(C:\\Windows\\x)", ws, ws, "win32")).toBeUndefined();
  });

  test("on POSIX a card name and its remembered rule round-trip", () => {
    const ws = "/srv/proj/workspace/S1";
    expect(relativeName(`tool:workspace_read(${ws}/~/x.txt)`, ws, ws, "linux")).toEqual({ command: "tool:workspace_read(./~/x.txt)", workspace: "real" });
    expect(decidedName("tool:workspace_read(./~/x.txt)", "real", ws, "linux", ws)).toBe(`tool:workspace_read(${ws}/~/x.txt)`);
  });
  test("on Windows the name the rules decide on round-trips: card name, then the remembered rule, a RuleCommand", async () => {
    // The given workspace has an 8.3 name (`RUNNER~1`); the rules resolve it to the long one.
    const env = virtualFs("win32", { "C:\\Users\\runneradmin\\proj\\workspace\\S1\\drafts\\cut.md": "file", "C:\\Users\\RUNNER~1": { link: "C:\\Users\\runneradmin" } });
    const given = "C:\\Users\\RUNNER~1\\proj\\workspace\\S1";
    const real = env.realpath(given);
    expect(real).toBe("C:\\Users\\runneradmin\\proj\\workspace\\S1");
    const permissions = providerPermissions({ rules: source([rule("drafts", "ask", "tool:Write(./drafts/*)")]), dirOf: () => "C:\\Users\\RUNNER~1\\proj", home: "C:\\Users\\runneradmin", platform: env });
    const S1 = { id: "S1", projectId: "P1", mode: "draft", role: "editor" } as unknown as Session;
    const x = await Effect.runPromise(permissions.explain(S1, { tool: "workspace_write", input: { path: "./drafts/cut.md", content: "x" } }));
    expect(x).toMatchObject({ decision: "ask", rule: "drafts", command: "tool:workspace_write(C:/Users/runneradmin/proj/workspace/S1/drafts/cut.md)" });
    const card = relativeName(x.command, given, real, "win32");
    expect(card).toEqual({ command: "tool:workspace_write(./drafts/cut.md)", workspace: "real" });
    const back = decidedName(card!.command, "real", given, "win32", real);
    expect(back).toBe(x.command);
    expect(Schema.is(RuleCommand)(back!)).toBe(true);
    // The given (8.3) root names the card too, and its remembered rule keeps that root's spelling.
    expect(relativeName("tool:workspace_write(C:/Users/RUNNER~1/proj/workspace/S1/drafts/cut.md)", given, real, "win32")).toEqual({ command: "tool:workspace_write(./drafts/cut.md)", workspace: "given" });
    expect(decidedName("tool:workspace_write(./drafts/cut.md)", "given", given, "win32", real)).toBe("tool:workspace_write(C:/Users/RUNNER~1/proj/workspace/S1/drafts/cut.md)");
    // Remembered for the session (an allow of exactly that command, proven a remember's), it lifts
    // the next identical call (#592).
    const kept = { ...rule("kept", "allow", back!), sessionId: "S1", projectId: "P1" };
    const asked = rule("drafts", "ask", "tool:Write(./drafts/*)");
    const lifted: RuleSource = { layers: () => ({ rules: [asked, kept], projects: new Map(), lifts: { remembered: new Map([[kept, { projectId: "P1", sessionId: "S1" }]]), projectOf: new Map([[kept, "P1"]]), projectIds: ["P1"] } }) };
    const remembered = providerPermissions({ rules: lifted, dirOf: () => "C:\\Users\\RUNNER~1\\proj", home: "C:\\Users\\runneradmin", platform: env });
    const again = await Effect.runPromise(remembered.explain(S1, { tool: "workspace_write", input: { path: "./drafts/cut.md", content: "x" } }));
    expect(again).toMatchObject({ decision: "allow" });
  });
});

describe("a built-in tool opens the file the rules decided on (#589 gap 3)", () => {
  test("a read, a write and a listing run on the decided file, and are refused targetChanged on another", async () => {
    const ws = join(dir, "ws");
    mkdirSync(join(ws, "sub"), { recursive: true });
    mkdirSync(join(ws, "other"), { recursive: true });
    writeFileSync(join(ws, "a.txt"), "a");
    writeFileSync(join(ws, "b.txt"), "b");
    const real = realpathSync.native(ws);
    // What a decision takes as it spells the path (`path-identity.ts`).
    const at = (...p: string[]) => decidedOf(join(real, ...p), hostEnv());
    expect(await workspaceTool("workspace_read", { path: "a.txt" }, ws, { opened: at("a.txt") })).toMatchObject({ ok: true, output: { content: "a" } });
    // Another file (a link swapped after the decision, as the tool would open it now): refused, never read.
    await expect(workspaceTool("workspace_read", { path: "a.txt" }, ws, { opened: at("b.txt") })).rejects.toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    await expect(workspaceTool("workspace_read", { path: "a.txt" }, ws, { opened: at("gone.txt") })).rejects.toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    // A write lands by name in the decided folder.
    expect(await workspaceTool("workspace_write", { path: "sub/n.txt", content: "n" }, ws, { opened: at("sub", "n.txt") })).toMatchObject({ ok: true });
    await expect(workspaceTool("workspace_write", { path: "sub/m.txt", content: "m" }, ws, { opened: at("other", "m.txt") })).rejects.toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    await expect(workspaceTool("workspace_write", { path: "sub/m.txt", content: "m" }, ws, { opened: at("sub", "o.txt") })).rejects.toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(existsSync(join(ws, "sub", "m.txt"))).toBe(false);
    // A new folder the write makes is the decided one too.
    expect(await workspaceTool("workspace_write", { path: "new/q.txt", content: "q" }, ws, { opened: at("new", "q.txt") })).toMatchObject({ ok: true });
    expect(await workspaceTool("workspace_list", { path: "sub" }, ws, { opened: at("sub") })).toMatchObject({ ok: true });
    await expect(workspaceTool("workspace_list", { path: "sub" }, ws, { opened: at("other") })).rejects.toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
  });

  test("an identity of 0 or all ones (a volume with no file ids, review O2) cannot be compared: none is taken", () => {
    expect(identity({ dev: 3n, ino: 7n })).toBe("3:7");
    expect(identity({ dev: 3n, ino: 0n })).toBeUndefined();
    expect(identity({ dev: 3n, ino: 0xffff_ffff_ffff_ffffn })).toBeUndefined();
    expect(identity({})).toBeUndefined();
  });

  test("a link swapped between the decision and the open is refused at the open (the built-in executor end to end)", async () => {
    const ws = join(dir, "ws2");
    mkdirSync(join(ws, "docs"), { recursive: true });
    mkdirSync(join(ws, "keys"), { recursive: true });
    writeFileSync(join(ws, "docs", "x.txt"), "docs text");
    writeFileSync(join(ws, "keys", "x.txt"), SECRET);
    symlinkSync(join(ws, "docs"), join(ws, "l"), DIR_LINK);
    const S = { id: "S9", projectId: "P1", mode: "draft", role: "editor" } as unknown as Session;
    const permissions = providerPermissions({ rules: source([rule("keys", "deny", "tool:Read(keys/*)")]), dirOf: () => proj });
    // The project's workspace is `ws2`, reached by `<proj>/workspace/S9`.
    mkdirSync(join(proj, "workspace"), { recursive: true });
    symlinkSync(ws, join(proj, "workspace", "S9"), DIR_LINK);
    // The tool runs after the decision: the link is swapped in between.
    const swapping: ToolExecutor = {
      run: async (c, signal) => {
        unlinkSync(join(ws, "l"));
        symlinkSync(join(ws, "keys"), join(ws, "l"), DIR_LINK);
        return builtinTools({ finPath: "/x" }).run(c, signal);
      },
    };
    const tools = ruledWorkspaceTools(swapping, { permissions, approvals: () => undefined, session: () => S, key: KEY, consume: () => {}, withdraw: () => {}, status: () => "pending" });
    const call: ToolCall = { sessionId: "S9", projectId: "P1", runId: "R1", callId: "C1", providerId: "p1", tool: "workspace_read", input: { path: "l/x.txt" }, cwd: join(proj, "workspace", "S9"), env: {} };
    // The tool's error, which the loop turns into the call's result (`tools.ts`).
    const e = await tools.run(call, new AbortController().signal).then(() => undefined, (x: unknown) => x);
    expect(e).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" }, fix: expect.stringMatching(/retry/i) });
    expect(JSON.stringify(e)).not.toContain(SECRET);
  });

  /**
   * One call through the built-in executor with `rules`, in a fresh workspace holding
   * `docs/f.txt` and `keys/secret.key`; `swap` runs after the decision, before the tool.
   */
  async function swapped(name: string, rules: Rule[], tool: string, input: unknown, swap: (ws: string) => void) {
    const ws = join(dir, name);
    mkdirSync(join(ws, "docs"), { recursive: true });
    mkdirSync(join(ws, "keys"), { recursive: true });
    writeFileSync(join(ws, "docs", "f.txt"), "docs text");
    writeFileSync(join(ws, "keys", "secret.key"), SECRET);
    const S = { id: name, projectId: "P1", mode: "draft", role: "editor" } as unknown as Session;
    mkdirSync(join(proj, "workspace"), { recursive: true });
    symlinkSync(ws, join(proj, "workspace", name), DIR_LINK);
    const permissions = providerPermissions({ rules: source(rules), dirOf: () => proj });
    const exec: ToolExecutor = { run: async (c, signal) => (swap(ws), builtinTools({ finPath: "/x" }).run(c, signal)) };
    const tools = ruledWorkspaceTools(exec, { permissions, approvals: () => undefined, session: () => S, key: KEY, consume: () => {}, withdraw: () => {}, status: () => "pending" });
    const call: ToolCall = { sessionId: name, projectId: "P1", runId: "R1", callId: "C1", providerId: "p1", tool, input, cwd: join(proj, "workspace", name), env: {} };
    const e = await tools.run(call, new AbortController().signal).then((o) => o, (x: unknown) => x);
    return { ws, e };
  }

  test("the decided file replaced by a link to a denied file inside the workspace is refused, never read (review B1)", async () => {
    const { e } = await swapped("swapLink", [rule("keys", "deny", "tool:Read(keys/*)")], "workspace_read", { path: "docs/f.txt" }, (ws) => {
      unlinkSync(join(ws, "docs", "f.txt"));
      symlinkOrSkip(join(ws, "keys", "secret.key"), join(ws, "docs", "f.txt"), false);
    });
    expect(e).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(JSON.stringify(e)).not.toContain(SECRET);
  });

  test("a hard link put at the decided path is refused, never read (review B1)", async () => {
    const { e } = await swapped("swapHard", [rule("keys", "deny", "tool:Read(keys/*)")], "workspace_read", { path: "docs/f.txt" }, (ws) => {
      unlinkSync(join(ws, "docs", "f.txt"));
      linkSync(join(ws, "keys", "secret.key"), join(ws, "docs", "f.txt"));
    });
    expect(e).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(JSON.stringify(e)).not.toContain(SECRET);
  });

  test("the decided folder replaced by a link to a denied folder: the write is refused and lands nowhere (review B1)", async () => {
    const { ws, e } = await swapped("swapDir", [rule("keys", "deny", "tool:Write(keys/*)")], "workspace_write", { path: "docs/new.txt", content: "planted" }, (w) => {
      renameSync(join(w, "docs"), join(w, "docs.old"));
      symlinkSync(join(w, "keys"), join(w, "docs"), DIR_LINK);
    });
    expect(e).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(existsSync(join(ws, "keys", "new.txt"))).toBe(false);
  });

  test("the decided folder replaced by another real folder of the same name: the write is refused (review B1)", async () => {
    const { ws, e } = await swapped("swapReal", [rule("keys", "deny", "tool:Write(keys/*)")], "workspace_write", { path: "docs/new.txt", content: "planted" }, (w) => {
      renameSync(join(w, "docs"), join(w, "docs.old"));
      renameSync(join(w, "keys"), join(w, "docs"));
    });
    expect(e).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(existsSync(join(ws, "docs", "new.txt"))).toBe(false);
  });

  test.skipIf(process.platform === "win32")("an append whose decided file became something else than a file is refused, never an overwrite (re-check O1)", async () => {
    const rules = [rule("keys", "deny", "tool:Read(keys/*)"), rule("wkeys", "deny", "tool:Write(keys/*)")];
    const { ws, e } = await swapped("swapFifo", rules, "workspace_write", { path: "docs/f.txt", content: "+", mode: "append" }, (w) => {
      unlinkSync(join(w, "docs", "f.txt"));
      execFileSync("mkfifo", [join(w, "docs", "f.txt")]);
    });
    expect(e).toMatchObject({ code: "CONFLICT", details: { reason: "targetChanged" } });
    expect(lstatSync(join(ws, "docs", "f.txt")).isFIFO()).toBe(true);
  });

  test("with nothing swapped the bound read, write and listing run (review B1)", async () => {
    const rules = [rule("keys", "deny", "tool:Read(keys/*)"), rule("wkeys", "deny", "tool:Write(keys/*)")];
    expect((await swapped("plainR", rules, "workspace_read", { path: "docs/f.txt" }, () => {})).e).toMatchObject({ ok: true, output: { content: "docs text" } });
    expect((await swapped("plainW", rules, "workspace_write", { path: "docs/sub/n.txt", content: "n" }, () => {})).e).toMatchObject({ ok: true });
    expect((await swapped("plainA", rules, "workspace_write", { path: "docs/f.txt", content: "+", mode: "append" }, () => {})).e).toMatchObject({ ok: true });
    expect((await swapped("plainL", rules, "workspace_list", { path: "docs" }, () => {})).e).toMatchObject({ ok: true });
  });
});

