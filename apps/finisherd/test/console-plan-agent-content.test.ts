// The console's plan shows agent-facing content and hook policies (8J Task 14), in the words
// `fin plugin plan` uses, and passes no control or bidirectional character of a package's text.
import type { InstallPlan } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { renderPlan } from "../src/console/plugin-render.ts";
import { autoUpdatable } from "../src/plugins/plans.ts";

const BAD = /[\u0000-\u0009\u000b-\u001f\u007f-\u009f؜‎‏‪-‮⁦-⁩]/;

const plan = (over: Record<string, unknown> = {}): InstallPlan =>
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
          title: "Editor",
          critic: true,
          tools: ["fin", "Read"],
          models: { builtin: "a/b" },
          budget: { tokens: 1000 },
          spawn: { roles: ["helper"], maxChildren: 2 },
          modeCeiling: "auto",
        },
      ],
      prompts: [{ id: "@acme/agents:make-shorts", role: "editor", mode: "draft", budget: { tokens: 500 } }],
      skills: [{ id: "@acme/agents:timeline-basics", title: "Timeline basics" }],
      diff: "--- roles/editor.json\n+++ roles/editor.json\n@@ -1,1 +1,1 @@\n-old\n+new\n",
    },
    ...over,
  }) as unknown as InstallPlan;

describe("the approval screen shows agent-facing content", () => {
  test("lists_roles_prompts_skills_critic_and_diff", () => {
    const text = renderPlan(plan()).lines.join("\n");
    for (const want of [
      "Role @acme/agents:editor — Editor",
      "critic: yes — it declares itself the critic",
      "tools: fin, Read",
      "models: builtin a/b",
      "budget: tokens 1000",
      "may start roles: helper (at most 2 at once)",
      "mode: up to auto",
      "Prompt @acme/agents:make-shorts — starts role editor in draft mode, budget tokens 500",
      "Skill @acme/agents:timeline-basics — Timeline basics",
      "Changes to agent-facing files since 1.0.0:",
      "  -old",
      "  +new",
      "never installed without your approval",
    ])
      expect(text).toContain(want);
  });

  test("hook_warnings_have_words_not_json", () => {
    const warnings = [
      { code: "blockingHooks", details: { handlers: [{ event: "PreCommand", handler: "lint", onTimeout: "block" }, { event: "UserPrompt", handler: "guard", onTimeout: "allow" }] } },
      { code: "addsAgentContext", details: { events: ["SessionStart", "UserPrompt"] } },
    ];
    const text = renderPlan(plan({ warnings })).lines.join("\n");
    expect(text).toContain("PreCommand lint (onTimeout block): if it fails, the action is refused");
    expect(text).toContain("UserPrompt guard (onTimeout allow): if it fails, the action goes on");
    expect(text).toContain("Adds text agents read: on SessionStart, UserPrompt");
    expect(text).not.toContain("blockingHooks");
  });

  test("agent_facing_update_never_auto", () => {
    expect(autoUpdatable(plan())).toBe(false);
    expect(autoUpdatable(plan({ agentFacing: false }))).toBe(true);
  });

  test("hostile_text_prints_no_control_or_bidi_character", () => {
    const p = plan();
    (p.agentContent!.roles[0] as { title: string }).title = "Ed\u001b[2Jitor‮";
    (p.agentContent as { diff: string }).diff = "-a\r+b\u009b\tc⁦\n";
    for (const line of renderPlan(p).lines) expect(line, line).not.toMatch(BAD);
  });

  test("format_tag_and_bidi_characters_print_escaped_not_removed", () => {
    const p = plan();
    (p.agentContent as { diff: string }).diff = "-a\r\n+say\u200bhi\u{e0041}\u202e\u001b[2J\n";
    const text = renderPlan(p).lines.join("\n");
    expect(text).toContain("+say\\u{200b}hi\\u{e0041}\\u{202e}\\u{1b}[2J");
    // A line change that only adds a carriage return is visible.
    expect(text).toContain("-a\\u{d}");
    for (const c of ["\u200b", "\u{e0041}", "\u202e", "\u001b"]) expect(text).not.toContain(c);
  });

  test("money_budget_and_a_too_large_diff_are_said", () => {
    const p = plan();
    (p.agentContent!.roles[0] as { budget: object }).budget = { tokens: 1000, moneyMicros: 5_000_000 };
    (p.agentContent as { diffTooLarge: boolean }).diffTooLarge = true;
    const text = renderPlan(p).lines.join("\n");
    expect(text).toContain("budget: tokens 1000, money $5.00");
    expect(text).toContain("(too large to show");
  });
});
