// `analysis.run` in the diagnostics journal (8C Task 21, Decision 26; pl §11 "Never recorded":
// transcript text, model URLs and file names). `finisherd` sends the raw plugin id and a raw
// payload to fin-node's `recordAnalysis`, which names the analyzer and the models (a bundled
// plugin's listed ones by their table name, any other by the journal's keyed hash; the key never
// reaches TypeScript) and drops every field it does not know. Nothing is sent while the journal is
// off. A refusal is logged, never thrown (as `jobs/journal-sink.ts`).
//
// - A finished `plugin.analyze` job is one `analysis.run` with `cacheHit: false`: its outcome,
//   `attempts` and error code; and, only when it succeeded, `inputSeconds` (the input's duration,
//   bucketed by fin-node), `rtfMilli` (the run's wall time, first start to end, over the input's
//   duration, times 1000) and the committed `artifact`. No field is faked for a failed job.
// - `recordCacheHit` is for 17-run: an RPC answered from the analysis cache is one `analysis.run`
//   with `cacheHit: true`, `attempts: 0`, no `models` (none ran) and no `rtfMilli` (no run to time);
//   `inputSeconds` is kept when the caller knows the input's duration.
// - `provider` is `cpu`: in 8C the host only runs the ONNX Runtime CPU provider
//   (`PluginContext.runtimes.onnxruntime`), so the host states it; a job never says.
// - `language` is the language the run was forced to (the job's input, else the recipe's), else
//   `und`: it is not known until the analyzer answers. fin-node reduces a tag to a listed
//   primary subtag or `other`.
import type { JobView } from "@finisher/contracts";
import type { Journal } from "@finisher/fin-node";

type Log = (level: "debug" | "warning", message: string) => void;
export type AnalysisJournal = Pick<Journal, "enabled" | "recordAnalysis">;

export const ANALYZE_KIND = "plugin.analyze";
const KV = 1;
/** Job ids whose `analysis.run` is recorded (the engine may announce a job again after a restart). */
const SEEN_CAP = 1000;
/** `rtfMilli` is a u32. */
const U32_MAX = 4_294_967_295;

/** The raw payload `recordAnalysis` takes (see its documentation in `@finisher/fin-node`). */
export interface AnalysisRunPayload {
  readonly analyzer: string;
  readonly models: ReadonlyArray<string>;
  readonly language: string;
  readonly outcome: "succeeded" | "failed" | "cancelled" | "interrupted";
  readonly code?: string;
  readonly inputSeconds?: number;
  readonly rtfMilli?: number;
  readonly provider: "cpu";
  readonly cacheHit: boolean;
  readonly attempts: number;
  readonly artifact?: string;
}

interface AnalyzeParamsView {
  readonly analyzer?: unknown;
  readonly artifact?: unknown;
  readonly input?: { readonly durationMs?: unknown; readonly language?: unknown };
  readonly models?: ReadonlyArray<{ readonly id?: unknown }>;
  readonly recipe?: { readonly input?: { readonly language?: unknown } };
}

const str = (v: unknown): string | undefined => (typeof v === "string" && v.length > 0 ? v : undefined);

/** The plugin id of a job's `via.plugin` (`<id>@<version>`). */
function pluginIdOf(via: string | undefined): string | undefined {
  if (via === undefined) return undefined;
  const at = via.lastIndexOf("@");
  return at > 0 ? via.slice(0, at) : undefined;
}

const TERMINAL = new Set(["succeeded", "failed", "cancelled", "interrupted"]);

/**
 * The `analysis.run` of a finished `plugin.analyze` job, with the raw plugin id; `undefined` for
 * another kind, a job that has not ended or one that names no plugin or analyzer.
 */
export function analysisRunOfJob(job: JobView): { readonly plugin: string; readonly payload: AnalysisRunPayload } | undefined {
  if (job.kind !== ANALYZE_KIND || job.finishedAt === undefined || !TERMINAL.has(job.state)) return undefined;
  const plugin = pluginIdOf(job.via?.plugin);
  const p = job.params as AnalyzeParamsView;
  const analyzer = str(p.analyzer);
  if (plugin === undefined || analyzer === undefined) return undefined;
  const outcome = job.state as AnalysisRunPayload["outcome"];
  const durationMs = typeof p.input?.durationMs === "number" && p.input.durationMs > 0 ? p.input.durationMs : undefined;
  const wallMs = job.startedAt === undefined ? undefined : Math.max(0, job.finishedAt - job.startedAt);
  const ok = outcome === "succeeded";
  const artifact = ok ? str((job.result as { artifact?: unknown } | undefined)?.artifact) : undefined;
  const code = ok ? undefined : job.error?.code;
  return {
    plugin,
    payload: {
      analyzer: `${plugin}:${analyzer}`,
      models: (p.models ?? []).flatMap((m) => str(m.id) ?? []),
      language: str(p.input?.language) ?? str(p.recipe?.input?.language) ?? "und",
      outcome,
      provider: "cpu",
      cacheHit: false,
      attempts: job.attempts,
      ...(code === undefined ? {} : { code }),
      ...(ok && durationMs !== undefined ? { inputSeconds: Math.ceil(durationMs / 1000) } : {}),
      ...(ok && durationMs !== undefined && wallMs !== undefined ? { rtfMilli: Math.min(U32_MAX, Math.round((wallMs * 1000) / durationMs)) } : {}),
      ...(artifact === undefined ? {} : { artifact }),
    },
  };
}

function send(journal: AnalysisJournal, log: Log, plugin: string, payload: AnalysisRunPayload, what: string): void {
  if (!journal.enabled) return;
  try {
    journal.recordAnalysis("analysis.run", KV, plugin, JSON.stringify(payload));
  } catch (e) {
    log("warning", `analysis: the journal refused ${what}: ${(e as Error).message}`);
  }
}

/** Records a finished `plugin.analyze` job; returns whether it was one that ended. */
export function recordAnalysisJob(journal: AnalysisJournal, log: Log, job: JobView): boolean {
  const run = analysisRunOfJob(job);
  if (run === undefined) return false;
  send(journal, log, run.plugin, run.payload, `job ${job.id}'s analysis.run`);
  return true;
}

/** What `recordCacheHit` is told of an analysis answered from the cache. */
export interface CacheHit {
  /** The analyzer's plugin (`@publisher/name`). */
  readonly plugin: string;
  /** The analyzer's id in the plugin's manifest. */
  readonly analyzer: string;
  /** The forced language, if any. */
  readonly language?: string | undefined;
  /** The input's duration, if known. */
  readonly durationMs?: number | undefined;
  /** The cached artifact's id. */
  readonly artifact: string;
}

/** An analysis answered from the cache (module documentation): `cacheHit: true`, `attempts: 0`. */
export function recordCacheHit(journal: AnalysisJournal, log: Log, hit: CacheHit): void {
  const seconds = hit.durationMs !== undefined && hit.durationMs > 0 ? Math.ceil(hit.durationMs / 1000) : undefined;
  send(
    journal,
    log,
    hit.plugin,
    {
      analyzer: `${hit.plugin}:${hit.analyzer}`,
      models: [],
      language: hit.language ?? "und",
      outcome: "succeeded",
      provider: "cpu",
      cacheHit: true,
      attempts: 0,
      ...(seconds === undefined ? {} : { inputSeconds: seconds }),
      artifact: hit.artifact,
    },
    "a cache hit's analysis.run",
  );
}

/**
 * Records an `analysis.run` for every `plugin.analyze` job the engine ends (once per job id).
 * Returns the unsubscribe.
 */
export function wireAnalysisJournal(d: { readonly engine: { onDone(listener: (job: JobView) => void): () => void }; readonly journal: AnalysisJournal; readonly log: Log }): () => void {
  const seen = new Set<string>();
  return d.engine.onDone((job) => {
    if (job.kind !== ANALYZE_KIND || seen.has(job.id)) return;
    if (!recordAnalysisJob(d.journal, d.log, job)) return;
    seen.add(job.id);
    if (seen.size > SEEN_CAP) seen.delete(seen.values().next().value as string);
  });
}
