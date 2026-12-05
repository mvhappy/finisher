// Which analyzer runs an analysis (plan 8C Task 17-run, Decision 19; fc §4.5, §4.6; the frozen
// interface `chooseAnalyzer`, `analyzersFor`, `pluginOfCall`):
// - **`analyzersFor(projectId)`** is the one site every analysis RPC, stage and `job.submit`
//   asks for the enabled analyzers (8I narrows it per project). The server installs its source
//   at start (`setAnalyzerSource`, `analysis/run-wiring.ts`): every enabled, active code plugin's
//   installed manifest's `contributes.analyzers`, with the manifest's models each names and the
//   grants its owner approved. Until a source is installed there are none.
// - **`chooseAnalyzer(kind, language, projectId?, named?)`**: among the enabled analyzers of
//   that artifact kind whose `appliesTo.languages` covers the language (absent: any; empty:
//   none, Decision 24; no language asked: any analyzer that lists one or more, which detects
//   it), the one the request names, else the bundled one, else `ANALYZER_NOT_FOUND`. A name is
//   a qualified id `<plugin>:<analyzer>` (fc §4.4), or a bundled analyzer's local id (fc §2.3:
//   a short name resolves only to what ships with the app). 8C knows only bundled defaults; 8I
//   inserts `defaults.provider.<capability>` (`transcribe:<language>`) and `PROVIDER_AMBIGUOUS`.
//   An analyzer of the kind that exists but covers no such language is
//   `ANALYSIS_LANGUAGE_UNSUPPORTED {language, supported}`.
// - **Per project (8I Task 11a, fc §4.6):** `chooseAnalyzer` with a `projectId` chooses among the
//   analyzers of plugins that project offers (`setAnalyzerOffer`, installed by
//   `customise/wiring.ts`: the enablement intersection; none installed, nothing is narrowed). A
//   named analyzer of a plugin the project does not offer answers `PLUGIN_NOT_ENABLED_FOR_PROJECT
//   {by}`; an unnamed choice passes it over. Without a project (a library file's analysis, Task
//   11b) the offer is the server-wide one: `managed`'s `forbid.plugins` alone. `analyzersFor`
//   itself stays the server's list. A server that will install an offer says so first
//   (`awaitAnalyzerOffer`, `server.ts`): until it is installed, `analyzerRefusal` (the library stage,
//   a queued analysis's prepare, a plugin's submit) waits for it instead of refusing nothing.
// - **`analyzerOfCall(rpc, params)`** names the analyzer and plugin an `analysis.run` /
//   `analysis.runLibrary` call would run, by the same choice, synchronously (8J Task 4: `commandsOf`
//   names the call `plugin:<id>/analyze:<analyzer>` for M5's `default.plugin-egress`): nothing for
//   any other call or one that asks for no analysis (no `kind`: refused before any is chosen), and
//   `unresolved` (with the analyzer it names, if any) for one no enabled analyzer would serve.
//   `pluginOfCall` is its plugin alone. Neither narrows per project (the offer is read
//   asynchronously): a hold it names for a plugin the project does not offer only asks more.
import type { FinError } from "@finisher/contracts";
import type { AnalyzerContribution, ModelRef, Permission } from "@finisher/core-types";
import { analysisLanguage } from "@finisher/fin-node";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { offeredAnalyzers } from "../plugins/offer-filter.ts";
import { fallback, shortName } from "../plugins/provenance.ts";
import { rangeMatches } from "./model-choice.ts";
import { type PolicyLatch, policyLatch } from "../policy-latch.ts";

/** An enabled analyzer as the host chooses and runs it. */
export interface AnalyzerRow {
  /** Its qualified id, `<plugin id>:<analyzer id>` (fc §4.4): the recipe's `spec.analyzer`. */
  readonly id: string;
  readonly plugin: { readonly id: string; readonly version: string; readonly source: string; readonly bundled: boolean };
  /** The permissions its plugin's owner approved for this version. */
  readonly grants: ReadonlyArray<Permission>;
  readonly contribution: AnalyzerContribution;
  /** The manifest's models this analyzer names, in its order; a run's, the subset it uses (`model-choice.ts`). */
  readonly models: ReadonlyArray<ModelRef>;
  /** Every model the analyzer names, when `models` is a run's subset (8C Task 29). */
  readonly allModels?: ReadonlyArray<ModelRef>;
}

/** The analyzers enabled for a project (`undefined`: a library file's, no project). */
export type AnalyzerSource = (projectId: string | undefined) => ReadonlyArray<AnalyzerRow>;

let source: AnalyzerSource = () => [];

/** Installs the server's source (`analyzersFor` reads it); the previous one is restored by the answer. */
export function setAnalyzerSource(next: AnalyzerSource): () => void {
  const prev = source;
  source = next;
  return () => {
    if (source === next) source = prev;
  };
}

/** The one site the enabled analyzers come from (fc §4.6; 8I narrows it per project). */
export function analyzersFor(projectId: string | undefined): ReadonlyArray<AnalyzerRow> {
  return source(projectId);
}

/**
 * What a project offers (`customise/offered.ts`): for each plugin id, the refusal of a plugin the
 * project does not offer (`PLUGIN_NOT_ENABLED_FOR_PROJECT`), else `undefined`.
 */
export type AnalyzerOffer = (projectId: string | undefined) => Effect.Effect<(pluginId: string) => FinError | undefined, FinError>;

let offer: AnalyzerOffer | undefined;
/** Set while an offer is announced and not installed yet (`awaitAnalyzerOffer`). */
let announced: PolicyLatch | undefined;

/**
 * The server installs an offer later (`server.ts`, before its job engine starts): until then
 * `analyzerRefusal` waits for it. The answer aborts the wait (a failed start, a close): waiters
 * fail `SERVER_SHUTTING_DOWN`, and a later server announces its own.
 */
export function awaitAnalyzerOffer(): () => void {
  if (offer !== undefined) return () => {};
  const mine = policyLatch("the analyzer offer");
  announced = mine;
  return () => {
    mine.abort();
    if (announced === mine) announced = undefined;
  };
}

/** Installs the server's offer (8I Task 11a); the previous one is restored by the answer. */
export function setAnalyzerOffer(next: AnalyzerOffer): () => void {
  const prev = offer;
  offer = next;
  announced?.open();
  announced = undefined;
  return () => {
    if (offer === next) offer = prev;
  };
}

/** The qualified id of a plugin's analyzer (fc §4.4). */
export const qualifiedAnalyzer = (plugin: string, analyzer: string): string => `${plugin}:${analyzer}`;

/** Whether `row` runs on `language` (module docs: absent any, empty none). */
export function covers(row: AnalyzerRow, language: string | undefined): boolean {
  const listed = row.contribution.appliesTo.languages;
  if (listed === undefined) return true;
  // Each listed tag a language range (RFC 4647 basic filtering, 8C Task 29 review): `pt` takes `pt-BR`.
  return language === undefined ? listed.length > 0 : listed.some((r) => rangeMatches(r, language));
}

const byId = (a: AnalyzerRow, b: AnalyzerRow): number => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

const notFound = (kind: string, named: string | undefined, language?: string): FinError =>
  finError(
    "ANALYZER_NOT_FOUND",
    named === undefined ? `no enabled analyzer makes a ${kind}` : `no enabled analyzer ${named} makes a ${kind}`,
    { kind, ...(named === undefined ? {} : { analyzer: named }), ...(language === undefined ? {} : { language }) },
    named === undefined ? "install or enable a plugin that analyzes this kind" : "name an enabled analyzer by its qualified id (<plugin>:<analyzer>)",
  );

const unsupported = (language: string | undefined, rows: ReadonlyArray<AnalyzerRow>): FinError => {
  const supported = [...new Set(rows.flatMap((r) => r.contribution.appliesTo.languages ?? []))].sort();
  return finError(
    "ANALYSIS_LANGUAGE_UNSUPPORTED",
    language === undefined ? "no enabled analyzer of this kind supports any language yet" : `no enabled analyzer of this kind supports ${language}`,
    // `und` (BCP 47's undetermined): no language was asked, and none is listed to detect.
    { language: language ?? "und", supported },
    supported.length === 0 ? "no language passes this analyzer's quality gate yet" : `analyze in one of: ${supported.join(", ")}`,
  );
};

/** The choice of module docs over `rows`, or why there is none. */
export function pickAnalyzer(rows: ReadonlyArray<AnalyzerRow>, kind: string, language: string | undefined, named?: string): AnalyzerRow | FinError {
  const ofKind = rows.filter((r) => r.contribution.artifact === kind);
  if (named !== undefined) {
    const hit = named.includes(":") ? ofKind.find((r) => r.id === named) : ofKind.filter((r) => shortName.reaches(r.plugin) && r.contribution.id === named).sort(byId)[0];
    if (hit === undefined) return notFound(kind, named);
    return covers(hit, language) ? hit : unsupported(language, [hit]);
  }
  if (ofKind.length === 0) return notFound(kind, undefined);
  const fit = ofKind.filter((r) => covers(r, language));
  const provider = fit.filter((r) => fallback.provides(r.plugin)).sort(byId)[0];
  if (provider !== undefined) return provider;
  // Something of the kind is enabled: a language none covers is the language's refusal; a fit
  // that is not bundled is not chosen unnamed (8I's defaults choose it).
  return fit.length === 0 ? unsupported(language, ofKind) : notFound(kind, undefined, language);
}

const isFinError = (v: AnalyzerRow | FinError): v is FinError => typeof (v as { code?: unknown }).code === "string";

/**
 * The analyzers `projectId` offers, and the refusal of a plugin it does not (none without a
 * project or an installed offer).
 */
export function offeredFor(projectId: string | undefined): Effect.Effect<{ readonly rows: ReadonlyArray<AnalyzerRow>; readonly refused: (pluginId: string) => FinError | undefined }, FinError> {
  return Effect.suspend(() => {
    const rows = analyzersFor(projectId);
    if (offer === undefined) return Effect.succeed({ rows, refused: () => undefined });
    return Effect.map(offer(projectId), (refused) => ({ rows: offeredAnalyzers(rows, (id) => refused(id) === undefined), refused }));
  });
}

/**
 * Why a plugin's analyzer may not run for `projectId` now (the installed offer; none installed:
 * nothing is refused). The library stage (no project) and a plugin's own `job.submit` ask it.
 */
export function analyzerRefusal(projectId: string | undefined): Effect.Effect<(pluginId: string) => FinError | undefined, FinError> {
  return Effect.suspend(() => {
    if (offer !== undefined) return offer(projectId);
    const pending = announced;
    return pending === undefined ? Effect.succeed(() => undefined) : Effect.andThen(pending.wait(), analyzerRefusal(projectId));
  });
}

/** Decision 19's choice for `projectId`'s analyzers (frozen interface; `named`: the request's `analyzer`). */
export function chooseAnalyzer(kind: string, language: string | undefined, projectId?: string, named?: string): Effect.Effect<AnalyzerRow, FinError> {
  return Effect.flatMap(offeredFor(projectId), ({ rows, refused }) => {
    // A named analyzer of a plugin the project does not offer is refused by why, not as missing.
    const hidden = named === undefined ? undefined : pickAnalyzer(analyzersFor(projectId), kind, language, named);
    const why = hidden === undefined || isFinError(hidden) ? undefined : refused(hidden.plugin.id);
    if (why !== undefined) return Effect.fail(why);
    const got = pickAnalyzer(rows, kind, language, named);
    return isFinError(got) ? Effect.fail(got) : Effect.succeed(got);
  });
}

/** The analyzer a call would run (module docs): its plugin and local id, or the name it asked for that none serves. */
export type AnalyzerOfCall = { readonly plugin: string; readonly analyzer: string } | { readonly unresolved: string };

/** An analyzer name as a call may spell it (a qualified id or a short one); anything else is shown as `?`. */
const ANALYZER_NAME = /^[a-z0-9@][a-z0-9@/:._-]{0,199}$/;

/** The analyzer an `analysis.run`/`analysis.runLibrary` call would run (module docs). */
export function analyzerOfCall(rpc: string, params: unknown): AnalyzerOfCall | undefined {
  if ((rpc !== "analysis.run" && rpc !== "analysis.runLibrary") || params === null || typeof params !== "object") return undefined;
  const p = params as { projectId?: unknown; kind?: unknown; language?: unknown; analyzer?: unknown };
  if (typeof p.kind !== "string") return undefined;
  const named = typeof p.analyzer === "string" ? p.analyzer : undefined;
  const unresolved = { unresolved: named !== undefined && ANALYZER_NAME.test(named) ? named : "?" };
  const projectId = rpc === "analysis.run" && typeof p.projectId === "string" ? p.projectId : undefined;
  let language: string | undefined;
  try {
    language = typeof p.language === "string" ? analysisLanguage(p.language) : undefined;
  } catch {
    return unresolved;
  }
  const got = pickAnalyzer(analyzersFor(projectId), p.kind, language, named);
  return isFinError(got) ? unresolved : { plugin: got.plugin.id, analyzer: got.contribution.id };
}

/** The plugin an `analysis.run`/`analysis.runLibrary` call would run; nothing otherwise. */
export function pluginOfCall(rpc: string, params: unknown): string | undefined {
  const a = analyzerOfCall(rpc, params);
  return a !== undefined && "plugin" in a ? a.plugin : undefined;
}
