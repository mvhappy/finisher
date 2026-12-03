// A child an agent spawns keeps to its parent's harness and provider (readiness audit AGENT-6,
// spec agent §6.3): the same harness and provider as the parent, unless a person present starts
// it (#624); otherwise `INVALID_REQUEST {reason: childHarness|childProvider}`. Checked in the planner and
// over RPC (`agent.session.start` from a session's own credential).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Principal, Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { credentialPath } from "../src/agent/credentials.ts";
import { sessionPlanner } from "../src/agent/planner.ts";
import type { StartRequest } from "../src/agent/runtime-deps.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, ok, tx } from "./support/ndjson-client.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";
import { BUNDLED_ROLES } from "./support/agents-pack.ts";

const AGENT: Principal = { kind: "agent", id: "S0", scopes: [], projects: ["P1"], branches: "*", human: false } as unknown as Principal;
const parent = (harness: Session["harness"], provider: Session["provider"]) => ({ id: "S0", projectId: "P1", mode: "draft", role: "editor", harness, provider }) as unknown as Session;
const start = (over: Partial<StartRequest> = {}): StartRequest => ({ projectId: "P1", role: "fixer", prompt: "fix it", ...over }) as StartRequest;

const planner = (o: { hasKey?: boolean } = {}) =>
  sessionPlanner({
    roles: BUNDLED_ROLES,
    catalogue: { describe: () => ({ source: "unknown", capabilities: { tools: true }, weights: "unknown" }) } as never,
    harnesses: () => new Set(["builtin", "claudeCode", "codex", "fake"] as never[]),
    hasKey: () => o.hasKey ?? true,
    local: () => ({ baseUrl: "http://127.0.0.1:1" }) as never,
    localModels: async () => ["qwen"],
    claude: async () => ({ models: [{ value: "default", resolvedModel: "claude-x" }] }) as never,
    codex: async () => ({ models: [{ id: "synth-a", displayName: "A", isDefault: true }] }) as never,
  });

const failure = (p: Promise<unknown>) => p.then(
  () => undefined,
  (e: unknown) => e,
);

describe("AGENT-6: a spawned child's harness and provider", () => {
  test("a local-only parent cannot start an OpenRouter or a CLI child", async () => {
    const local = parent("builtin", "local");
    expect(await failure(planner().plan(start({ provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }), AGENT, local))).toMatchObject({
      code: "INVALID_REQUEST",
      details: { field: "provider", reason: "childProvider" },
    });
    for (const harness of ["claudeCode", "codex"] as const) {
      expect(await failure(planner().plan(start({ harness }), AGENT, local)), harness).toMatchObject({ code: "INVALID_REQUEST", details: { field: "harness", reason: "childHarness" } });
    }
  });

  test("a CLI parent cannot start a child of another CLI or another provider", async () => {
    expect(await failure(planner().plan(start({ harness: "codex" }), AGENT, parent("claudeCode", "anthropic")))).toMatchObject({ details: { reason: "childHarness" } });
    // A CLI's child is never built-in: no built-in preset is the CLI's provider.
    for (const more of [{}, { provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }, { provider: "local", model: "qwen" }] as const) {
      const e = (await failure(planner().plan(start({ harness: "builtin", ...more }), AGENT, parent("claudeCode", "anthropic")))) as { details: unknown; fix: string; message: string };
      expect(e, JSON.stringify(more)).toMatchObject({ code: "INVALID_REQUEST", details: { reason: "childHarness" } });
      // The fix names what works, never `anthropic` as a built-in preset.
      expect(e.fix).toContain("same harness and provider as the parent");
      expect(`${e.message} ${e.fix}`).not.toMatch(/or builtin|with anthropic/);
    }
    // A built-in parent's child names another preset: the fix says what works.
    const e = (await failure(planner().plan(start({ provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }), AGENT, parent("builtin", "local")))) as { fix: string };
    expect(e.fix).toContain("same harness and provider as the parent");
    // A test-harness parent's child is a test-harness child.
    expect(await failure(planner().plan(start({ harness: "builtin", model: "qwen" }), AGENT, parent("fake", "local")))).toMatchObject({ details: { reason: "childHarness" } });
  });

  test("the parent's harness and provider are allowed", async () => {
    expect(await planner().plan(start({ model: "qwen" }), AGENT, parent("builtin", "local"))).toMatchObject({ harness: "builtin", provider: "local" });
    expect(await planner().plan(start({ provider: "local", model: "qwen" }), AGENT, parent("builtin", "local"))).toMatchObject({ harness: "builtin", provider: "local" });
    expect(await planner().plan(start({}), AGENT, parent("fake", "local"))).toMatchObject({ harness: "fake", provider: "local" });
    expect(await planner().plan(start({ model: "anthropic/claude-sonnet-5.5" }), AGENT, parent("builtin", "openrouter"))).toMatchObject({ harness: "builtin", provider: "openrouter" });
    expect(await planner().plan(start({ model: "default" }), AGENT, parent("claudeCode", "anthropic"))).toMatchObject({ harness: "claudeCode", provider: "anthropic" });
  });

  test("a person present may start any child", async () => {
    expect(await planner().plan(start({ provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }), PEOPLE, parent("builtin", "local"), { personPresent: true })).toMatchObject({ provider: "openrouter" });
  });

  // #624: a person's principal is not a person present (its connection may come from an agent
  // session's process), so without `personPresent` the child keeps its parent's reach.
  test("a person's principal without a person present is held to the parent's reach", async () => {
    expect(await failure(planner().plan(start({ provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }), PEOPLE, parent("builtin", "local")))).toMatchObject({ code: "INVALID_REQUEST", details: { field: "provider", reason: "childProvider" } });
    expect(await failure(planner().plan(start({ harness: "codex" }), PEOPLE, parent("claudeCode", "anthropic"), { personPresent: false }))).toMatchObject({ details: { reason: "childHarness" } });
  });
});

describe("AGENT-6 over RPC: agent.session.start from a session's credential", () => {
  const hooks = process.env.FIN_TEST_HOOKS;
  let tmp: string;
  let server: AgentServer | undefined;
  beforeAll(() => {
    process.env.FIN_TEST_HOOKS = "1";
  });
  afterAll(() => {
    if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
    else process.env.FIN_TEST_HOOKS = hooks;
  });
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "finisherd-child-harness-"));
  });
  afterEach(async () => {
    await server?.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  test("a running session's spawn of another harness is refused before anything starts", async () => {
    const serverData = join(tmp, "server-data");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    const msg = { type: "message", role: "assistant", blocks: [{ type: "text", text: "on it" }] };
    server = new AgentServer(serverData, { timers: false, fakeScripts: [{ name: "parent", turns: [[{ emit: [msg] }, { awaitAnswer: "never" }]] }] });
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    ok(await commit(local, projectId, tx("01T00000000000000000000001", 0, [addAsset()])));
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "fake", prompt: "go" }));
    const t0 = Date.now();
    while (server.core.store.get(session.id)!.status !== "running") {
      if (Date.now() - t0 > 8000) throw new Error("the parent never ran");
      await new Promise((r) => setTimeout(r, 10));
    }
    const parentClient = await server.agent(credentialPath(server.core.store.root, session.id));
    const count = () => server!.core.store.list({ projects: [projectId] }).sessions.length;
    const before = count();
    for (const more of [{ harness: "codex" }, { harness: "claudeCode" }, { harness: "builtin", provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }]) {
      const e = await parentClient.call("agent.session.start", { projectId, role: "fixer", prompt: "brief", ...more });
      expect(e, JSON.stringify(more)).toMatchObject({ ok: false, error: { code: "INVALID_REQUEST", details: { field: "harness", reason: "childHarness" } } });
    }
    expect(count()).toBe(before);
    // The parent's own harness is fine.
    expect(ok<{ sessionInfo: Session }>(await parentClient.call("agent.session.start", { projectId, role: "fixer", prompt: "brief" })).sessionInfo).toMatchObject({ parent: session.id, harness: "fake" });
  });
});
