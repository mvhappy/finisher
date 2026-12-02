// The install plan's agent content as a caller who is not a person present is shown it (8J Task 14
// review; fc §6.3): the diff is withheld with its size said, the text a package wrote is scrubbed
// (M2) and titles are capped; a person present gets the plan as it is. `plugin.plan` is the one
// handler `plugin_install` and `plugin_update` share.
import type { InstallPlan } from "@finisher/core-types";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { planForCaller, TITLE_MAX } from "../src/plugins/plan-for-caller.ts";
import { pluginHandlers } from "../src/plugins/rpc.ts";
import { AGENT, as, CONSOLE, MCP, run } from "./support/plugins-fixture.ts";

const DIFF = "--- roles/editor.json\n+++ roles/editor.json\n@@ -1,1 +1,1 @@\n-old\n+new\n";
const plan = (): InstallPlan =>
  ({
    planId: "p0",
    digest: "d",
    action: "update",
    from: "1.0.0",
    plugin: { id: "@acme/agents", version: "1.1.0", kind: "content", displayName: "agents", publisher: "Acme" },
    source: { kind: "registry", registryId: "team" },
    permissions: [],
    diff: { added: [], widened: [], removed: [], riskUp: false },
    risk: "low",
    licence: { spdx: "MIT", class: "permissive" },
    bytes: 100,
    warnings: [],
    agentFacing: true,
    treeHash: "0",
    expiresAt: 1_700_000_000_000,
    agentContent: {
      roles: [
        {
          id: "@acme/agents:editor",
          title: `Ed\u001b[2J‮itor​${"x".repeat(300)}`,
          critic: true,
          tools: ["fin", "Read"],
          models: { builtin: "a/b" },
          budget: { tokens: 1000 },
          spawn: { roles: ["helper"], maxChildren: 2 },
          modeCeiling: "auto",
        },
      ],
      prompts: [{ id: "@acme/agents:make-shorts", role: "editor", mode: "draft" }],
      skills: [{ id: "@acme/agents:timeline-basics", title: "Timeline​basics\u{e0041} in /home/olhapi/secret/dir" }],
      diff: DIFF,
    },
  }) as unknown as InstallPlan;

const handlers = (p: InstallPlan) => pluginHandlers({ plugins: { lifecycle: { plan: () => Effect.succeed({ plan: p }) } } as never, audit: { append: () => undefined } as never, guard: (_tag, self) => self });

describe("plugin.plan for a caller who is not a person present", () => {
  for (const [who, name] of [[AGENT, "agent"], [MCP, "mcp"]] as const)
    test(`${name}_gets_no_diff_and_scrubbed_titles`, async () => {
      const p = plan();
      const shown = await run(handlers(p)["plugin.plan"]({ id: "@acme/agents", update: true }, as(who)));
      const c = shown.agentContent!;
      expect(c.diff).toBeUndefined();
      expect(c.diffWithheld).toEqual({ reason: "notPresent", bytes: Buffer.byteLength(DIFF) });
      const [role] = c.roles;
      expect(role!.title.startsWith("Ed [2J itor ")).toBe(true);
      expect(Array.from(role!.title).length).toBeLessThanOrEqual(TITLE_MAX);
      expect(c.skills[0]!.title).not.toMatch(/[​\u{e0041}]/u);
      expect(c.skills[0]!.title).not.toContain("/home/olhapi/secret");
      // Ids and structure stay; the digest is the plan's own.
      expect(role!.id).toBe("@acme/agents:editor");
      expect(role).toMatchObject({ critic: true, tools: ["fin", "Read"], modeCeiling: "auto", spawn: { roles: ["helper"], maxChildren: 2 } });
      expect(c.prompts).toEqual([{ id: "@acme/agents:make-shorts", role: "editor", mode: "draft" }]);
      expect(shown.digest).toBe(p.digest);
    });

  test("a_person_present_gets_the_plan_unchanged", async () => {
    const p = plan();
    const before = JSON.stringify(p);
    const shown = await run(handlers(p)["plugin.plan"]({ id: "@acme/agents", update: true }, as(CONSOLE)));
    expect(JSON.stringify(shown)).toBe(before);
    expect(shown.agentContent!.diff).toBe(DIFF);
  });

  test("a_too_large_diff_withholds_its_true_size_not_the_summary_size", () => {
    const p = plan();
    Object.assign(p.agentContent as object, { diff: "The text diff is 2000000 bytes, more than the 1048576 a plan carries.\n", diffTooLarge: true, diffBytes: 2_000_000 });
    const shown = planForCaller(p, false).agentContent!;
    expect(shown.diff).toBeUndefined();
    expect(shown.diffWithheld).toEqual({ reason: "notPresent", bytes: 2_000_000 });
  });

  test("a_plan_without_agent_content_is_untouched_and_the_input_is_not_mutated", () => {
    const bare = { ...plan(), agentContent: undefined } as unknown as InstallPlan;
    expect(planForCaller(bare, false)).toBe(bare);
    const p = plan();
    const before = JSON.stringify(p);
    planForCaller(p, false);
    expect(JSON.stringify(p)).toBe(before);
  });
});
