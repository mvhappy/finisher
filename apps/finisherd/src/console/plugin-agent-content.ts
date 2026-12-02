// What the console's plan shows of agent-facing content and hooks (8J Task 14; fc §3.2, §9): a
// pack's roles (tools, models, budget, spawn, mode ceiling, and whether the role declares the
// critic), saved prompts and skills, an update's text diff of every agent-facing file, and the
// `blockingHooks` and `addsAgentContext` warnings with the policy a failing handler follows. The
// wording matches `fin plugin plan` (`crates/fin/src/commands/plugin_plan.rs`). Every text a
// package wrote goes through `shown`: a control, format (zero-width, tag) or bidi character is
// printed as `\u{…}`, never passed on, so a title or a line of a diff cannot rewrite the screen
// or hide text, and a change that only swaps such a character stays visible.
import type { InstallPlan } from "@finisher/core-types";
import { CONTROL_CHARS } from "../plugins/host/log.ts";

/** `value` as one line with every control, format and bidi character shown as `\u{…}`. */
const shown = (value: unknown): string => String(value).replace(CONTROL_CHARS, (c) => `\\u{${(c.codePointAt(0) ?? 0).toString(16)}}`);

/** Micro-USD as money: `$5.00`, `$0.0015`. */
const usd = (micros: number): string => {
  const [whole = "0", frac = ""] = (micros / 1_000_000).toFixed(6).replace(/0+$/, "").split(".");
  return `$${whole}.${frac.padEnd(2, "0")}`;
};

/** The warnings this module words, so the plan's catch-all list leaves them out. */
export const HOOK_WARNINGS: ReadonlySet<string> = new Set(["blockingHooks", "addsAgentContext"]);

const pairs = (o: object | null | undefined): string => {
  const e = Object.entries(o ?? {}).filter(([, v]) => v !== undefined && v !== null);
  return e.length === 0 ? "none" : e.map(([k, v]) => (k === "moneyMicros" && typeof v === "number" ? `money ${usd(v)}` : `${shown(k)} ${shown(v)}`)).join(", ");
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
        out.push(`  ${shown(h.event)} ${shown(h.handler)} (onTimeout ${shown(h.onTimeout)}): ${policy}`);
      }
    } else if (w.code === "addsAgentContext") {
      out.push(`Adds text agents read: on ${((d.events ?? []) as ReadonlyArray<string>).map(shown).join(", ")}`);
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
    out.push(`  Role ${shown(r.id)} — ${shown(r.title)}`);
    out.push(r.critic ? "    critic: yes — it declares itself the critic, so what it approves counts as a review" : "    critic: no");
    out.push(`    tools: ${r.tools.map(shown).join(", ")}`);
    out.push(`    models: ${pairs(r.models)}`);
    out.push(`    budget: ${pairs(r.budget)}`);
    out.push(
      r.spawn == null
        ? "    may start roles: none"
        : `    may start roles: ${r.spawn.roles.map(shown).join(", ")}${r.spawn.maxChildren == null ? "" : ` (at most ${shown(r.spawn.maxChildren)} at once)`}`,
    );
    out.push(`    mode: up to ${shown(r.modeCeiling)}`);
  }
  for (const p of c.prompts) {
    const budget = p.budget == null || pairs(p.budget) === "none" ? "" : `, budget ${pairs(p.budget)}`;
    out.push(`  Prompt ${shown(p.id)} — starts role ${shown(p.role)} in ${shown(p.mode)} mode${budget}`);
  }
  for (const s of c.skills) out.push(`  Skill ${shown(s.id)} — ${shown(s.title)}`);
  if (c.diff != null) {
    out.push(`Changes to agent-facing files since ${shown(plan.from ?? "the installed version")}:`);
    if (c.diffTooLarge === true) out.push("  (too large to show: the changed files and their sizes)");
    for (const line of c.diff.split("\n")) if (line !== "") out.push(`  ${shown(line.replaceAll("\t", "  "))}`);
  } else if (c.diffWithheld != null) out.push(`Changes to agent-facing files are not shown to this caller (${shown(c.diffWithheld.bytes)} bytes): a person present sees them.`);
  else if (plan.action !== "install") out.push("No agent-facing file changed.");
  return out;
}
