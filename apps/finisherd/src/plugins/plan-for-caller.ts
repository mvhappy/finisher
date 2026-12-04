// The install plan as a caller who is not a person present is shown it (8J Task 14 review, fc §6.3
// channel table): a plan's `agentContent` is text a package wrote that reaches a model when an
// agent or an MCP client plans (`plugin.plan`, which `plugin_install` and `plugin_update` share).
// For those callers the diff of agent-facing files is withheld (its size is said), every other
// string of the content goes through the M2 scrub (control, format and bidi characters become
// spaces, host paths are stripped) and a title is at most `TITLE_MAX` characters. A person present
// is shown the plan as it is. The digest is over the full plan and does not change: the plan
// stored for approval is never this view.
import type { InstallPlan } from "@finisher/core-types";
import { dataScrubber, scrubData } from "./host/command-data.ts";
import { hostRoots } from "./host/log.ts";

/** The longest title an agent-facing plan shows, in characters. */
export const TITLE_MAX = 120;

/** Keys whose strings are ids and structure (ids, a prompt's role, the modes), kept as they are. */
const KEPT = new Set(["id", "role", "mode", "modeCeiling"]);

function walk(v: unknown, scrub: (t: string) => string, key?: string): unknown {
  if (typeof v === "string") return key !== undefined && KEPT.has(key) ? v : (scrubData(v, scrub) as string);
  if (Array.isArray(v)) return v.map((x) => walk(x, scrub, key));
  if (v !== null && typeof v === "object") return Object.fromEntries(Object.entries(v as Record<string, unknown>).map(([k, x]) => [k, walk(x, scrub, k)]));
  return v;
}

const cap = (title: string): string => {
  const chars = Array.from(title);
  return chars.length <= TITLE_MAX ? title : `${chars.slice(0, TITLE_MAX - 1).join("")}…`;
};

/** `plan` as a caller is shown it; `present`: a person is present (the plan is returned as it is). */
export function planForCaller(plan: InstallPlan, present: boolean): InstallPlan {
  const c = plan.agentContent;
  if (present || c == null) return plan;
  const scrub = dataScrubber(hostRoots());
  const { diff, diffBytes, ...rest } = c;
  const body = walk(rest, scrub) as Omit<typeof c, "diff" | "diffBytes">;
  const shown = {
    ...body,
    roles: body.roles.map((r) => ({ ...r, title: cap(r.title) })),
    skills: body.skills.map((s) => ({ ...s, title: cap(s.title) })),
    ...(diff == null ? {} : { diffWithheld: { reason: "notPresent" as const, bytes: diffBytes ?? Buffer.byteLength(diff) } }),
  };
  return { ...plan, agentContent: shown };
}
