// The chain's gate of an agent's library stages (8J Task 4 review, rounds 2–4; plugins-first-class
// §6.3 M5, "Decided (judge, 2026-11-30)"). A library's analyzer stages run as the server's:
// `library/pump.ts` submits their jobs as `system`, long after the call that activated them, so no
// ask can be bound to the code that runs. A stage is standing automation, not one call, so an
// `agent` or `mcp` principal's `library.set` is refused (`HUMAN_ONLY {reason: stageEgress |
// stageUnknown}`, before its handler kicks the pump) when it would:
// - **turn on an egress stage**: an analyzer stage of a non-bundled plugin that holds `net` or
//   `secrets`, ticked "agents may call this plugin unasked" or not, or whose record cannot be read
//   (fails closed);
// - **turn on an unknown stage**: a name that is neither an enabled analyzer's library stage nor a
//   stage the server registered that runs no plugin code (a built-in stage), so fails closed;
// - **edit a library running an egress stage** (item i): while the library's stages (its list, or
//   the defaults an empty list runs) include an egress stage, any change of its stages (a removal,
//   a replacement, re-pointing one to another plugin) or of what they run on (`include`,
//   `exclude`, `kinds`, `paused`, `hydrate`).
// An empty list runs the default stages (`library/stages.ts` `runsStage`): each default analyzer
// stage is checked the same way. A person's change is never refused here (the handler checks the
// names as before), and a stage a person enabled runs as before, while its enabler still reaches
// the library (`library/stage-enablers.ts`). The check runs twice: in the chain, before the
// handler, and again at the write (`library/admin.ts` `setLibrary`, inside the registry's
// transaction), for the principal the chain carried.
import { actsForAgent, type FinError, type Principal } from "@finisher/contracts";
import { Effect } from "effect";
import type { PolicyRule } from "../chain/policy.ts";
import { finError } from "../errors.ts";
import type { PluginRecord, PluginRecords } from "../agent/rules-plugin-holds.ts";
import { type AnalyzerRow, analyzersFor } from "./choose.ts";
import { stageNameOf } from "./stage-name.ts";
import { egressDefault, installedBy } from "../plugins/provenance.ts";
import { personPresent } from "../principal.ts";

/** What `library.set` may change that a library's stages run on (item i; the stages list itself too). */
export const STAGE_SCOPE_FIELDS = ["stages", "include", "exclude", "kinds", "paused", "hydrate"] as const;

export interface StageGateDeps {
  /** The plugins' grants and agent-access records (`plugins/agent-access.ts` `pluginRecordsFor`). */
  readonly records: PluginRecords;
  /** A stage the server registered (`StagePump.registered`): whether it runs plugin code; undefined: none by that name. */
  readonly registered: (name: string) => { readonly plugin: boolean } | undefined;
  /** The analyzers (default: `analyzersFor(undefined)`, a library file's). */
  readonly analyzers?: () => ReadonlyArray<AnalyzerRow>;
  /** The library a call names, by id or name (the chain's gate; the write passes its row): its stages now. */
  readonly library?: (ref: string) => { readonly stages: ReadonlyArray<string> } | undefined;
}

const field = (payload: unknown, key: string): unknown => (payload !== null && typeof payload === "object" ? (payload as Record<string, unknown>)[key] : undefined);

/** Whether agents may activate a stage of `plugin` (finding 4): a bundled plugin's, or one whose record reaches no egress. */
function agentsMay(records: PluginRecords, plugin: string, preset: boolean): boolean {
  if (preset) return true;
  let record: PluginRecord | undefined;
  try {
    record = records.of(plugin);
  } catch {
    return false;
  }
  return record !== undefined && !record.perms.some((p) => p === "net" || p === "secrets");
}

/**
 * Whether the gate treats `principal` as an agent's (module docs): an `agent` or `mcp` principal,
 * or a person's whose request no person made (`present` false: its connection's peer process is an
 * agent session's, or cannot be told apart from one; the chain's `personPresent`, AM-Q6), refused
 * as the chain refuses such a request a human-only scope.
 */
const asAgent = (principal: Principal, present: boolean): boolean => actsForAgent(principal) || !present;

/** `HUMAN_ONLY {reason: stageEgress | stageUnknown}`: what an agent may not activate, and what a person does instead. */
function refused(reason: "stageEgress" | "stageUnknown", stages: readonly string[], plugins: readonly string[], principal: Principal, edit = false): FinError {
  const egress = reason === "stageEgress";
  return finError(
    "HUMAN_ONLY",
    egress
      ? edit
        ? `library.set needs a person: ${principal.kind} principals cannot change a library whose stages of ${plugins.join(", ")} can send data out (${stages.join(", ")})`
        : `library.set needs a person: ${principal.kind} principals cannot turn on library stages of ${plugins.join(", ")}, which can send data out (${stages.join(", ")})`
      : `library.set needs a person: ${principal.kind} principals cannot turn on library stages the server does not know (${stages.join(", ")})`,
    // The stages and plugins are named in the message: `HUMAN_ONLY`'s details have no field for them.
    { tag: "library.set", reason, principal: principal.kind, where: "console" },
    egress
      ? `A library stage keeps running on its own, so agents never turn on or change one that can send data out, even for a plugin ticked "agents may call this plugin unasked". Agent: ask the person to do it. Person: use the Finisher app or \`finisherd library set\`, after checking that you want it.`
      : "Check the stage names: only the library stages of enabled analyzers and the server's own stages can be turned on. A person can set the list from the Finisher app or `finisherd library set`.",
  );
}

/** The `PolicyRule` (module docs); appended before the command rules in `handler-ctx.ts`. */
export function libraryStageGate(d: StageGateDeps): PolicyRule {
  return (input) =>
    Effect.sync(() => {
      if (input.tag !== "library.set") return undefined;
      const ref = field(input.payload, "id");
      const current = typeof ref === "string" ? d.library?.(ref) : undefined;
      // A person's principal counts as one only while a person is present (AM-Q6); any other is judged by its kind.
      // person-check: presence is asked of a person's principal only (`personPresent`); a non-person's is its kind's business
      const present = !input.principal.human || input.origin === undefined || personPresent(input.principal, input.origin);
      const deny = libraryRefusal(d, input.principal, input.payload, current, present);
      return deny === undefined ? undefined : { deny };
    });
}

/** The library stages a list runs, by name, with their plugin: the named ones, or the defaults an empty list runs. */
function stagesOf(d: StageGateDeps, stages: readonly unknown[]): { readonly activated: Array<{ readonly name: string; readonly plugin: string; readonly preset: boolean }>; readonly unknown: string[] } {
  const rows = (d.analyzers ?? (() => analyzersFor(undefined)))().filter((r) => r.contribution.stage?.library === true);
  const byName = new Map(rows.map((r) => [stageNameOf(r.plugin.id, r.contribution.id), r] as const));
  const activated: Array<{ readonly name: string; readonly plugin: string; readonly preset: boolean }> = [];
  const unknown: string[] = [];
  if (stages.length === 0) {
    for (const [name, r] of byName) if (r.contribution.stage?.default === true) activated.push({ name, plugin: r.plugin.id, preset: egressDefault.preset(r.plugin) });
  } else {
    for (const s of stages) {
      const name = typeof s === "string" ? s : String(s);
      const r = typeof s === "string" ? byName.get(s) : undefined;
      if (r !== undefined) activated.push({ name, plugin: r.plugin.id, preset: egressDefault.preset(r.plugin) });
      else if (typeof s !== "string" || d.registered(s)?.plugin !== false) unknown.push(name);
    }
  }
  return { activated, unknown };
}

/** The library stages the analyzers declare (`library/stage-hold.ts` `DeclaredStage`), registered or not. */
export function declaredStages(d: Pick<StageGateDeps, "analyzers">): Array<{ readonly name: string; readonly plugin: string; readonly appInstalled: boolean; readonly default: boolean }> {
  return (d.analyzers ?? (() => analyzersFor(undefined)))()
    .filter((r) => r.contribution.stage?.library === true)
    .map((r) => ({ name: stageNameOf(r.plugin.id, r.contribution.id), plugin: r.plugin.id, appInstalled: installedBy.appAnalyzer(r.plugin), default: r.contribution.stage?.default === true }));
}

/** A library stage's plugin by its name, as the analyzers list it (a stage a list names that is not registered now: `library/stage-hold.ts`). */
export function stagePluginOf(d: Pick<StageGateDeps, "analyzers">, name: string): { readonly plugin: string; readonly appInstalled: boolean } | undefined {
  const r = (d.analyzers ?? (() => analyzersFor(undefined)))().find((x) => x.contribution.stage?.library === true && stageNameOf(x.plugin.id, x.contribution.id) === name);
  return r === undefined ? undefined : { plugin: r.plugin.id, appInstalled: installedBy.appAnalyzer(r.plugin) };
}

/** Why `principal` may not set `stages` (module docs), else undefined: the gate's check, also run at the write. */
export function stageRefusal(d: StageGateDeps, principal: Principal, stages: unknown, present = true): FinError | undefined {
  if (!asAgent(principal, present) || !Array.isArray(stages)) return undefined;
  const { activated, unknown } = stagesOf(d, stages);
  if (unknown.length > 0) return refused("stageUnknown", unknown, [], principal);
  const egress = activated.filter((a) => !agentsMay(d.records, a.plugin, a.preset));
  if (egress.length === 0) return undefined;
  return refused("stageEgress", egress.map((a) => a.name), [...new Set(egress.map((a) => a.plugin))], principal);
}

/**
 * Why `principal` may not apply `patch` to a library whose stages are `current` (module docs: an
 * egress stage turned on, or a library running one edited), else undefined.
 */
export function libraryRefusal(d: StageGateDeps, principal: Principal, patch: unknown, current: { readonly stages: ReadonlyArray<string> } | undefined, present = true): FinError | undefined {
  if (!asAgent(principal, present)) return undefined;
  const touched = STAGE_SCOPE_FIELDS.filter((f) => field(patch, f) !== undefined);
  if (touched.length > 0 && current !== undefined) {
    const running = stagesOf(d, current.stages).activated.filter((a) => !agentsMay(d.records, a.plugin, a.preset));
    if (running.length > 0) return refused("stageEgress", running.map((a) => a.name), [...new Set(running.map((a) => a.plugin))], principal, true);
  }
  return stageRefusal(d, principal, field(patch, "stages"), present);
}
