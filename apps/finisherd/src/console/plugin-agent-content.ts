// What the console's plan shows of agent-facing content and hooks (8J Task 14; fc §3.2, §9): a
// pack's roles (tools, models, budget, spawn, mode ceiling, and whether the role declares the
// critic), saved prompts and skills, an update's text diff of every agent-facing file, and the
// `blockingHooks` and `addsAgentContext` warnings with the policy a failing handler follows. The
// wording matches `fin plugin plan` (`crates/fin/src/commands/plugin_plan.rs`). Every text a
// package wrote goes through `safe`, so a title or a line of a diff cannot rewrite the screen.
import type { InstallPlan } from "@finisher/core-types";
import { safe } from "./safe.ts";

/** The warnings this module words, so the plan's catch-all list leaves them out. */
export const HOOK_WARNINGS: ReadonlySet<string> = new Set(["blockingHooks", "addsAgentContext"]);

const pairs = (o: object | null | undefined): string => {
  const e = Object.entries(o ?? {}).filter(([, v]) => v !== undefined && v !== null);
  return e.length === 0 ? "none" : e.map(([k, v]) => `${safe(k)} ${safe(v)}`).join(", ");
};

/** The `blockingHooks` and `addsAgentContext` warnings, in words. */
export function hookLines(plan: InstallPlan): string[] {
  const out: string[] = [];
  for (const w of plan.warnings ?? []) {
    const d = (w.details ?? {}) as Record<string, unknown>;
    if (w.code === "blockingHooks") {
      out.push("Hooks that can refuse an action:");
      for (const h of (d.handlers ?? []) as ReadonlyArray<{ event: string; handler: string; onTimeout: string }>) {
        const policy = h.onTimeout === "allow" ? "if it fails, the action goes on" : "if it fails, the action is refused";
        out.push(`  ${safe(h.event)} ${safe(h.handler)} (onTimeout ${safe(h.onTimeout)}): ${policy}`);
      }
    } else if (w.code === "addsAgentContext") {
      out.push(`Adds text agents read: on ${((d.events ?? []) as ReadonlyArray<string>).map(safe).join(", ")}`);
    }
  }
  return out;
}

/** The plan's roles, saved prompts and skills, and an update's diff, line by line. */
export function agentContentLines(plan: InstallPlan): string[] {
  const c = plan.agentContent;
  if (c == null) return [];
  const out = ["Agent-facing content:"];
  for (const r of c.roles) {
    out.push(`  Role ${safe(r.id)} — ${safe(r.title)}`);
    out.push(r.critic ? "    critic: yes — it declares itself the critic, so what it approves counts as a review" : "    critic: no");
    out.push(`    tools: ${r.tools.map(safe).join(", ")}`);
    out.push(`    models: ${pairs(r.models)}`);
    out.push(`    budget: ${pairs(r.budget)}`);
    out.push(
      r.spawn == null
        ? "    may start roles: none"
        : `    may start roles: ${r.spawn.roles.map(safe).join(", ")}${r.spawn.maxChildren == null ? "" : ` (at most ${safe(r.spawn.maxChildren)} at once)`}`,
    );
    out.push(`    mode: up to ${safe(r.modeCeiling)}`);
  }
  for (const p of c.prompts) {
    const budget = p.budget == null || pairs(p.budget) === "none" ? "" : `, budget ${pairs(p.budget)}`;
    out.push(`  Prompt ${safe(p.id)} — starts role ${safe(p.role)} in ${safe(p.mode)} mode${budget}`);
  }
  for (const s of c.skills) out.push(`  Skill ${safe(s.id)} — ${safe(s.title)}`);
  if (c.diff != null) {
    out.push(`Changes to agent-facing files since ${safe(plan.from ?? "the installed version")}:`);
    for (const line of c.diff.split("\n")) if (line !== "") out.push(`  ${safe(line.replaceAll("\t", "  "))}`);
  } else if (plan.action !== "install") out.push("No agent-facing file changed.");
  return out;
}
