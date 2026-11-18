// A child an agent spawns keeps to its parent's harness and provider (readiness audit AGENT-6,
// spec agent §6.3): only the parent's harness or `builtin`, and only the parent's provider,
// unless a person starts it; otherwise `INVALID_REQUEST {reason: childHarness|childProvider}`.
import type { Principal, Session } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import { sessionPlanner } from "../src/agent/planner.ts";
import { BUNDLED_ROLES } from "../src/agent/roles.ts";
import type { StartRequest } from "../src/agent/runtime-deps.ts";
import { PEOPLE } from "./support/runtime-doubles.ts";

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
    expect(await failure(planner().plan(start({ harness: "builtin", provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }), AGENT, parent("claudeCode", "anthropic")))).toMatchObject({
      details: { reason: "childProvider" },
    });
  });

  test("the parent's harness and provider, or builtin on the parent's provider, are allowed", async () => {
    expect(await planner().plan(start({ model: "qwen" }), AGENT, parent("builtin", "local"))).toMatchObject({ harness: "builtin", provider: "local" });
    expect(await planner().plan(start({ harness: "builtin", model: "qwen" }), AGENT, parent("fake", "local"))).toMatchObject({ harness: "builtin", provider: "local" });
    expect(await planner().plan(start({ model: "anthropic/claude-sonnet-5.5" }), AGENT, parent("builtin", "openrouter"))).toMatchObject({ harness: "builtin", provider: "openrouter" });
    expect(await planner().plan(start({ model: "default" }), AGENT, parent("claudeCode", "anthropic"))).toMatchObject({ harness: "claudeCode", provider: "anthropic" });
  });

  test("a person may start any child", async () => {
    expect(await planner().plan(start({ provider: "openrouter", model: "anthropic/claude-sonnet-5.5" }), PEOPLE, parent("builtin", "local"))).toMatchObject({ provider: "openrouter" });
  });
});
