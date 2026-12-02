// The library-stage hold (8J Task 4 review, round 5, #877; plugins-first-class §6.3 M5, "Decided
// (judge, 2026-12-01)"). One invariant: a stage job whose plugin holds `net` or `secrets` **now**
// (`egressNow`; never a plugin the app installs, `installedBy.appAnalyzer`) runs only while its
// recorded enabler (`stage-enablers.ts` `recordedEnablerOf`) is a **person** who still reaches the
// library. An agent's enabling, an unknown one (a row from before libraries 0002, which recorded
// `{}`), or a person who no longer reaches the library holds the stage until a person turns it on
// (`library.set` of `stages`: a person's list is the person's).
//
// `stageHold` is the one check, asked:
// - by the pump at each turn and again at submission, synchronously before `JobEngine.submit` (no
//   await between them: `library/pump.ts`), from the library's row as it is then;
// - by the plugin family at dispatch and at every retry (`plugins/host/program.ts` `jobRow`, which
//   `usable` and `program` ask), from the job's stage provenance (`host.stage`: the library, the
//   stage and the enabler it was submitted under), its plugin's record and grants now.
// A held job fails `STAGE_HELD {stage, reason}`, which costs its rows no attempt
// (`stage-outcome.ts` `FREE_CODES`); the library's view shows each held stage as a `STAGE_HELD
// {stage, reason}` warning whose message names what a person runs.
import type { FinError } from "@finisher/contracts";
import type { PluginRecord } from "../agent/rules-plugin-holds.ts";
import { finError } from "../errors.ts";
import type { LibraryWarning, StageSpec } from "./api.ts";
import { type EnablerReach, type Enablers, isPersonEnabler, recordedEnablerOf } from "./stage-enablers.ts";

export const STAGE_HELD = "STAGE_HELD";
/** Why a stage is held: open on the wire (`needsPerson` today). */
export type StageHoldReason = "needsPerson";

/** A stage job's provenance (`SubmitSpec.host.stage`): never in a view, never a worker's. */
export interface StageProvenance {
  readonly library: string;
  readonly stage: string;
  /** Absent: none was recorded (a legacy row). */
  readonly enabler?: string;
}

/** Whether a stage's plugin can send data out now: `net` or `secrets`, or a record that cannot be read; never one the app installs. */
export function egressNow(record: PluginRecord | undefined, appInstalled: boolean): boolean {
  if (appInstalled) return false;
  return record === undefined || record.perms.some((p) => p === "net" || p === "secrets");
}

/** `records.of(id)`, or undefined when it cannot be read (`egressNow` then fails closed). */
export function pluginRecordOrNone(records: { readonly of: (id: string) => PluginRecord | undefined } | undefined, id: string): PluginRecord | undefined {
  try {
    return records?.of(id);
  } catch {
    return undefined;
  }
}

/** The invariant (module docs): why the stage is held, else undefined. `reach` unbound fails closed. */
export function stageHold(p: { readonly egress: boolean; readonly library: string; readonly enabler: string | undefined }, reach: EnablerReach | undefined): StageHoldReason | undefined {
  if (!p.egress) return undefined;
  if (p.enabler === undefined || reach === undefined || !isPersonEnabler(p.enabler)) return "needsPerson";
  return reach(p.enabler, p.library) ? undefined : "needsPerson";
}

const isObj = (v: unknown): v is Record<string, unknown> => v !== null && typeof v === "object" && !Array.isArray(v);

/** The stage provenance a job's `host` carries, else undefined (not a library stage's job). */
export function provenanceOf(host: unknown): StageProvenance | undefined {
  const s = isObj(host) ? host["stage"] : undefined;
  if (!isObj(s) || typeof s["library"] !== "string" || typeof s["stage"] !== "string") return undefined;
  return { library: s["library"], stage: s["stage"], ...(typeof s["enabler"] === "string" ? { enabler: s["enabler"] } : {}) };
}

/** What a person runs to turn a held stage on: `library` is the library's id. */
const FIX = (library: string) => `A person turns it on again with \`finisherd library set ${library} --stages <name>,…\` (or \`--default-stages\`), or from the Finisher app.`;

/** Why: the words of the hold. */
const WHY = (stage: string) => `The library stage ${stage} is held: its plugin can send data out, and no person who reaches this library turned it on (an agent did, it was turned on before Finisher recorded who did, or that person no longer reaches the library).`;

/** The error a held stage's job fails with. */
export function stageHeldError(p: StageProvenance, reason: StageHoldReason): FinError {
  return finError(STAGE_HELD, WHY(p.stage), { stage: p.stage, reason }, FIX(p.library));
}

/** The library warning of a held stage (`LibraryViewSchema.warnings`); `library` is its id (a name may not survive a shell). */
export function stageHeldWarning(library: string, stage: string, reason: StageHoldReason): { code: string; message: string; details: { stage: string; reason: string } } {
  return { code: STAGE_HELD, message: `${WHY(stage)} ${FIX(library)}`, details: { stage, reason } };
}

/** A stage as the hold reads it: a registered one's spec, or what is known of one not registered now. */
export type HoldSpec = Pick<StageSpec, "name"> & Partial<Pick<StageSpec, "job" | "plugin" | "appInstalled">>;

/** A library stage an analyzer declares (`analysis/stage-gate.ts` `declaredStages`): its plugin, and whether an empty list runs it. */
export type DeclaredStage = HoldSpec & { readonly plugin: string; readonly default: boolean };

/** What the pump asks the hold of (`StagePump.egressOf`, `enablerReaches`; set by `handler-ctx.ts`). */
export interface HoldHooks {
  /** Whether the stage's plugin can send data out now (a stage named only: resolved by its name). */
  readonly egressOf: ((spec: HoldSpec) => boolean) | undefined;
  readonly enablerReaches: EnablerReach | undefined;
}

type HeldLib = { readonly id: string; readonly name: string; readonly stages: ReadonlyArray<string>; readonly stageEnablers?: Enablers };

/** Why `spec` is held in library `row` now, else undefined: `stageHold` over the row's recorded enabler. */
export function holdOf(h: HoldHooks, row: Omit<HeldLib, "name">, spec: HoldSpec): StageHoldReason | undefined {
  return stageHold({ egress: h.egressOf?.(spec) === true, library: row.id, enabler: recordedEnablerOf(row, spec) }, h.enablerReaches);
}

/** The provenance a stage's job carries (`SubmitSpec.host`): the library, the stage, its recorded enabler. */
export function stageHost(row: Omit<HeldLib, "name">, spec: HoldSpec): { readonly stage: StageProvenance } {
  const enabler = recordedEnablerOf(row, spec);
  return { stage: { library: row.id, stage: spec.name, ...(enabler === undefined ? {} : { enabler }) } };
}

/**
 * The held ones of library `row`'s stages, as its view's warnings: the registered stages it runs
 * (`registered`), and each it would run that is not registered now (one waiting for a model, or
 * for its plugin), which runs once it is: a stage its list names, or with an empty list each
 * default stage an analyzer declares (`declared`).
 */
export function heldWarnings(h: HoldHooks, row: HeldLib, registered: ReadonlyArray<StageSpec>, declared: ReadonlyArray<DeclaredStage> = []): LibraryWarning[] {
  const named = new Set(registered.map((s) => s.name));
  const byName = new Map(declared.map((d) => [d.name, d] as const));
  const waiting: HoldSpec[] = row.stages.length > 0 ? row.stages.filter((n) => !named.has(n)).map((name) => byName.get(name) ?? { name }) : declared.filter((d) => d.default && !named.has(d.name));
  const specs: HoldSpec[] = [...registered, ...waiting];
  return specs.flatMap((s) => {
    const reason = holdOf(h, row, s);
    return reason === undefined ? [] : [stageHeldWarning(row.id, s.name, reason)];
  });
}
