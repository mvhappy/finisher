// The chain's gate of an agent's library stages (8J Task 4 review, round 2; plugins-first-class
// §6.3 M5). A library's analyzer stages run as the server's: `library/pump.ts` submits their jobs
// as `system`, long after the call that activated them, so no ask can be bound to the code that
// runs. An `agent` or `mcp` principal's `library.set` naming `stages` is therefore refused
// (`HUMAN_ONLY`, before its handler kicks the pump) when it would activate:
// - **an egress stage**: an analyzer stage whose plugin holds `net` or `secrets` and is not ticked
//   "agents may call this plugin unasked", or whose record cannot be read (fails closed);
// - **an unknown stage**: a name that is neither an enabled analyzer's library stage nor a stage
//   the server registered that runs no plugin code (a built-in stage), so fails closed.
// An empty list runs the default stages (`library/stages.ts` `runsStage`): each default analyzer
// stage is checked the same way. A call that sets no `stages` runs the stages a person set, and a
// person's change is never refused here (the handler checks the names as before). A stage a
// person enabled runs as before: nothing of this is carried to the pump.
// The check runs twice: in the chain, before the handler, and again at the write
// (`library/admin.ts` `setLibrary`, `stageRefusal` inside the registry's transaction), for the
// principal the chain carried, so a tick cleared between the two never lets the list be written.
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import { Effect } from "effect";
import type { PolicyRule } from "../chain/policy.ts";
import { finError } from "../errors.ts";
import type { PluginRecord, PluginRecords } from "../agent/rules-plugin-holds.ts";
import { type AnalyzerRow, analyzersFor } from "./choose.ts";
import { stageNameOf } from "./stage-name.ts";

export interface StageGateDeps {
  /** The plugins' grants and agent-access records (`plugins/agent-access.ts` `pluginRecordsFor`). */
  readonly records: PluginRecords;
  /** A stage the server registered (`StagePump.registered`): whether it runs plugin code; undefined: none by that name. */
  readonly registered: (name: string) => { readonly plugin: boolean } | undefined;
  /** The analyzers (default: `analyzersFor(undefined)`, a library file's). */
  readonly analyzers?: () => ReadonlyArray<AnalyzerRow>;
}

const field = (payload: unknown, key: string): unknown => (payload !== null && typeof payload === "object" ? (payload as Record<string, unknown>)[key] : undefined);

/** Whether agents may activate a stage of the plugin `record` is of: it reaches no egress, or a person ticked it. */
function unasked(records: PluginRecords, plugin: string): boolean {
  let record: PluginRecord | undefined;
  try {
    record = records.of(plugin);
  } catch {
    return false;
  }
  return record !== undefined && (record.unasked || !record.perms.some((p) => p === "net" || p === "secrets"));
}

/** `HUMAN_ONLY {reason: stageEgress | stageUnknown}`: what an agent may not activate, and what a person does instead. */
function refused(reason: "stageEgress" | "stageUnknown", stages: readonly string[], plugins: readonly string[], principal: Principal): FinError {
  const egress = reason === "stageEgress";
  return finError(
    "HUMAN_ONLY",
    egress
      ? `library.set needs a person: ${principal.kind} principals cannot turn on library stages of ${plugins.join(", ")}, which can send data out (${stages.join(", ")})`
      : `library.set needs a person: ${principal.kind} principals cannot turn on library stages the server does not know (${stages.join(", ")})`,
    // The stages and plugins are named in the message: `HUMAN_ONLY`'s details have no field for them.
    { tag: "library.set", reason, principal: principal.kind, where: "console" },
    egress
      ? `Only you, the owner of this Finisher server, can turn these stages on: use the Finisher app or \`finisherd library set\`, or tick "agents may call this plugin unasked" for ${plugins.join(", ")} first. If an agent asked for this, check that you want it before you do it yourself.`
      : "Check the stage names: only the library stages of enabled analyzers and the server's own stages can be turned on. A person can set the list from the Finisher app or `finisherd library set`.",
  );
}

/** The `PolicyRule` (module docs); appended before the command rules in `handler-ctx.ts`. */
export function libraryStageGate(d: StageGateDeps): PolicyRule {
  return (input) =>
    Effect.sync(() => {
      if (input.tag !== "library.set") return undefined;
      const deny = stageRefusal(d, input.principal, field(input.payload, "stages"));
      return deny === undefined ? undefined : { deny };
    });
}

/** Why `principal` may not set `stages` (module docs), else undefined: the gate's check, also run at the write. */
export function stageRefusal(d: StageGateDeps, principal: Principal, stages: unknown): FinError | undefined {
  if (!actsForAgent(principal) || !Array.isArray(stages)) return undefined;
  const rows = (d.analyzers ?? (() => analyzersFor(undefined)))().filter((r) => r.contribution.stage?.library === true);
  const byName = new Map(rows.map((r) => [stageNameOf(r.plugin.id, r.contribution.id), r] as const));
  const activated: Array<{ readonly name: string; readonly plugin: string }> = [];
  const unknown: string[] = [];
  if (stages.length === 0) {
    for (const [name, r] of byName) if (r.contribution.stage?.default === true) activated.push({ name, plugin: r.plugin.id });
  } else {
    for (const s of stages) {
      const name = typeof s === "string" ? s : String(s);
      const r = typeof s === "string" ? byName.get(s) : undefined;
      if (r !== undefined) activated.push({ name, plugin: r.plugin.id });
      else if (typeof s !== "string" || d.registered(s)?.plugin !== false) unknown.push(name);
    }
  }
  if (unknown.length > 0) return refused("stageUnknown", unknown, [], principal);
  const egress = activated.filter((a) => !unasked(d.records, a.plugin));
  if (egress.length === 0) return undefined;
  return refused("stageEgress", egress.map((a) => a.name), [...new Set(egress.map((a) => a.plugin))], principal);
}
