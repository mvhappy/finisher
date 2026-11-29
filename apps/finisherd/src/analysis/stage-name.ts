// The library stage of an analyzer (plan 8C Task 18, `stage.ts`): its name, and the stages a
// `library.set` would run (8J Task 4 review, finding 2: `agent/command-of.ts` names such a call
// by each stage's plugin, so `default.plugin-egress` asks before the pump submits its jobs as
// `system`). Apart from `stage.ts` so that naming a call reads no library or catalogue module.
import { blake3Hex } from "@finisher/fin-node";
import { STAGE_NAME } from "../library/stage-name.ts";
import { type AnalyzerRow, analyzersFor } from "./choose.ts";

export const STAGE_PREFIX = "analyze:";

/** The stage name of `plugin`'s `analyzer` (`stage.ts` module docs). */
export function stageNameOf(plugin: string, analyzer: string): string {
  const plain = `${STAGE_PREFIX}${plugin.replace(/^@/, "").replace("/", ".")}:${analyzer}`;
  return STAGE_NAME.test(plain) ? plain : `${STAGE_PREFIX}${blake3Hex(Buffer.from(`${plugin}:${analyzer}`)).slice(0, 16)}`;
}

/** A library reference as a per-plugin name spells it: lowercase, or `?` (never rememberable) when it is not a plain id or name. */
const LIBRARY_REF = /^[A-Za-z0-9_.-]{1,64}$/;

/** A plugin stage a `library.set` would run, and the library it names. */
export interface StageOfCall {
  readonly plugin: string;
  readonly analyzer: string;
  readonly library: string;
}

/**
 * The analyzer stages a `library.set` naming `stages` would run (`library/stages.ts`
 * `runsStage`: the listed ones, or every default one for an empty list), each with its plugin;
 * nothing for a call that sets no `stages`. The other fields that kick the pump (`kinds`,
 * `paused`) run the stages a person set.
 */
export function stagesOfCall(rpc: string, params: unknown, rows: ReadonlyArray<AnalyzerRow> = analyzersFor(undefined)): StageOfCall[] | undefined {
  if (rpc !== "library.set" || params === null || typeof params !== "object") return undefined;
  const p = params as { id?: unknown; stages?: unknown };
  if (!Array.isArray(p.stages)) return undefined;
  const listed = p.stages.filter((s): s is string => typeof s === "string");
  const library = typeof p.id === "string" && LIBRARY_REF.test(p.id) ? p.id.toLowerCase() : "?";
  return rows
    .filter((r) => r.contribution.stage?.library === true && (listed.length === 0 ? r.contribution.stage.default === true : listed.includes(stageNameOf(r.plugin.id, r.contribution.id))))
    .map((r) => ({ plugin: r.plugin.id, analyzer: r.contribution.id, library }));
}
