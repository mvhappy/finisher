// The model choice (plan 8C Task 29; owner decisions 2026-11-27 and 2026-11-28): which of an
// analyzer's models a run uses. A person chooses models on this server (`models.choose`); only
// chosen ones are fetched, and an analysis runs on chosen ones alone.
// - **An analyzer whose `appliesTo.languages` is empty** (Decision 24: no language passed its
//   gate) has no stage and no run, whatever is chosen (review B1): `ANALYSIS_LANGUAGE_UNSUPPORTED`.
// - **A model serves** the languages its manifest lists (`ModelRef.languages`), each a language
//   range (RFC 4647 §3.3.1 basic filtering, as fin-plugin-api's `range_matches`: `pt` serves
//   `pt-BR`); absent: every language. **A language's models** are the analyzer's models that
//   serve it, and when any model lists languages, a language counts only when one of them lists
//   it (review optional 1: never one served by the every-language models alone).
// - **A forced language** (the request's, the project's content language): its models, each
//   chosen, else `MODEL_MISSING {models}` naming the unchosen ones, the fix the picker.
// - **No language** (the analyzer detects it): when no model lists languages, every model (owner,
//   2026-11-28). Otherwise the analyzer's languages are its `appliesTo.languages` when listed and
//   non-empty, else every language its models list, and a language is **available** when its models are
//   all chosen and ready (none ready yet: all chosen, so a download is waited for): exactly one
//   available is forced, as a forced run, so the recipe holds it; two or more detect on the
//   union of their models; none is `MODEL_MISSING` naming every unchosen model.
// - **The recipe's models and the job's** are that subset ([`selectModels`], the narrowed row);
//   the analyze kind's `prepare` and a plugin's `job.submit` refuse any other ([`subsetRefusal`]).
// - **A detected language outside the chosen ones**: the analyzer fails asking for a model the
//   job was not given (`ANALYSIS_FAILED {stage: model, reason: missing, model}`); the host turns
//   that into `ANALYSIS_LANGUAGE_NOT_CHOSEN {detected, available, model}` ([`detectedLanguageError`]):
//   `detected` the languages that model serves outside the available ones.
import type { FinError } from "@finisher/contracts";
import type { ModelRef } from "@finisher/core-types";
import { finError } from "../errors.ts";
import type { AnalyzerRow } from "./choose.ts";

/** What a run knows of the choice: chosen for a plugin, and ready on this server, by SHA-256. */
export interface ModelChoiceView {
  chosen(plugin: string, sha256: string): boolean;
  ready(sha256: string): boolean;
}

/** The fix that names where a person chooses models (owner, 2026-11-28: never `fin`, which is refused). */
export const PICKER_FIX = "a person chooses them in the client's models picker, or with finisherd models choose <model> on the server; then run this again";

/** An analyzer row narrowed to the models a run uses, and the language it forces (none: it detects). */
export interface Selection {
  readonly row: AnalyzerRow;
  readonly language?: string;
}

/** RFC 4647 §3.3.1 basic filtering: `range` matches `tag` when equal, or `tag` continues it after a `-` (ignoring case). */
export function rangeMatches(range: string, tag: string): boolean {
  const r = range.toLowerCase();
  const t = tag.toLowerCase();
  return t === r || t.startsWith(`${r}-`);
}

/** Whether `m` serves `language` (absent `languages`: every one). */
export const serves = (m: Pick<ModelRef, "languages">, language: string): boolean => m.languages == null || m.languages.some((r) => rangeMatches(r, language));

/** Whether a model `lists` `language` (not merely serves every language). */
const lists = (m: Pick<ModelRef, "languages">, language: string): boolean => m.languages != null && m.languages.some((r) => rangeMatches(r, language));

/** An analyzer offering no language yet (Decision 24): no stage, no run (review B1). */
export const gated = (row: Pick<AnalyzerRow, "contribution">): boolean => row.contribution.appliesTo.languages?.length === 0;

/** The languages `row` offers: its `appliesTo.languages`, else its models' listed ones. */
export const offeredLanguages = (row: Pick<AnalyzerRow, "contribution" | "models">): string[] =>
  row.contribution.appliesTo.languages !== undefined ? [...row.contribution.appliesTo.languages] : [...new Set(row.models.flatMap((m) => m.languages ?? []))].sort();

/**
 * Whether a forced `language` is one `row` runs (re-check O2): its `appliesTo.languages` covers
 * it (absent: any), and when any model lists languages, one lists it (never the every-language
 * models alone).
 */
export function offers(row: Pick<AnalyzerRow, "contribution" | "models">, language: string): boolean {
  const listed = row.contribution.appliesTo.languages;
  if (listed !== undefined && !listed.some((r) => rangeMatches(r, language))) return false;
  return !row.models.some((m) => m.languages != null) || row.models.some((m) => lists(m, language));
}

export const unsupported = (language: string | undefined, supported: ReadonlyArray<string> = []): FinError =>
  finError(
    "ANALYSIS_LANGUAGE_UNSUPPORTED",
    supported.length === 0 ? "no language passes this analyzer's quality gate yet" : `this analyzer does not run ${language}`,
    { language: language ?? "und", supported: [...supported] },
    supported.length === 0 ? "no language passes this analyzer's quality gate yet" : `analyze in one of: ${supported.join(", ")}`,
  );

/** The analyzer's languages a detecting run picks among (module docs); empty: no model lists one (every model is used). */
export function languagesOf(row: Pick<AnalyzerRow, "contribution" | "models">): string[] {
  if (!row.models.some((m) => m.languages != null)) return [];
  const listed = row.contribution.appliesTo.languages;
  if (listed !== undefined && listed.length > 0) return [...listed];
  return [...new Set(row.models.flatMap((m) => m.languages ?? []))].sort();
}

/** `language`'s models, in the analyzer's order. */
export const modelsFor = (row: Pick<AnalyzerRow, "models">, language: string): ModelRef[] => row.models.filter((m) => serves(m, language));

/** `row` running on `models` (the recipe's and the job's), the full list kept for the runtime class. */
const narrowed = (row: AnalyzerRow, models: ReadonlyArray<ModelRef>): AnalyzerRow => ({ ...row, models, allModels: row.allModels ?? row.models });

const missing = (models: ReadonlyArray<ModelRef>): FinError =>
  finError("MODEL_MISSING", `models ${models.map((m) => m.id).join(", ")} are not chosen on this server`, { models: models.map((m) => m.id) }, PICKER_FIX);

/** The languages whose models are all `ok`, and the union of their models in the analyzer's order. */
function available(row: AnalyzerRow, languages: ReadonlyArray<string>, ok: (m: ModelRef) => boolean): { readonly languages: string[]; readonly models: ModelRef[] } {
  const got = languages.filter((l) => row.models.some((m) => lists(m, l)) && modelsFor(row, l).every(ok));
  const shas = new Set(got.flatMap((l) => modelsFor(row, l).map((m) => m.sha256)));
  return { languages: got, models: row.models.filter((m) => shas.has(m.sha256)) };
}

/** The models a run of `row` in `language` (none: it detects) uses, or `MODEL_MISSING` with the picker (module docs). */
export function selectModels(row: AnalyzerRow, language: string | undefined, view: ModelChoiceView): Selection | FinError {
  if (gated(row)) return unsupported(language);
  const chosen = (m: ModelRef) => view.chosen(row.plugin.id, m.sha256);
  const of = (models: ReadonlyArray<ModelRef>, forced?: string): Selection | FinError => {
    const unchosen = models.filter((m) => !chosen(m));
    if (unchosen.length > 0) return missing(unchosen);
    return { row: narrowed(row, models), ...(forced === undefined ? {} : { language: forced }) };
  };
  if (language !== undefined) return offers(row, language) ? of(modelsFor(row, language), language) : unsupported(language, offeredLanguages(row));
  const languages = languagesOf(row);
  if (languages.length === 0) return of(row.models);
  const ready = available(row, languages, (m) => chosen(m) && view.ready(m.sha256));
  const pick = ready.languages.length > 0 ? ready : available(row, languages, chosen);
  if (pick.languages.length === 0) return missing(row.models.filter((m) => !chosen(m)));
  return pick.languages.length === 1 ? of(pick.models, pick.languages[0]) : of(pick.models);
}

/** A library stage's models: those of its languages chosen and ready, or `undefined` while there are none (module docs). */
export function stageSelection(row: AnalyzerRow, view: ModelChoiceView): Selection | undefined {
  if (gated(row)) return undefined;
  const ok = (m: ModelRef) => view.chosen(row.plugin.id, m.sha256) && view.ready(m.sha256);
  const languages = languagesOf(row);
  if (languages.length === 0) return row.models.every(ok) ? { row: narrowed(row, row.models) } : undefined;
  const got = available(row, languages, ok);
  if (got.languages.length === 0) return undefined;
  return { row: narrowed(row, got.models), ...(got.languages.length === 1 ? { language: got.languages[0]! } : {}) };
}

/**
 * Why a job's `models` are not the subset a run of `row` in `language` uses (`prepare`, a
 * plugin's `job.submit`): `unsupported` (the analyzer offers no language yet), `models` (another
 * set), `notChosen` (one is not chosen); `undefined` when
 * they are. A detecting run's models are the union of two or more languages' models (one
 * language is forced), or every model when no model lists a language.
 */
export function subsetRefusal(row: Pick<AnalyzerRow, "contribution" | "models">, language: string | undefined, models: ReadonlyArray<{ readonly id: string; readonly sha256: string }>, chosen: (sha256: string) => boolean): "unsupported" | "models" | "notChosen" | undefined {
  if (gated(row) || (language !== undefined && !offers(row, language))) return "unsupported";
  const have = new Set(models.map((m) => m.sha256));
  const same = (want: ReadonlyArray<ModelRef>) => want.length === have.size && want.every((m) => have.has(m.sha256));
  let ok: boolean;
  if (language !== undefined) ok = same(modelsFor(row, language));
  else {
    const languages = languagesOf(row);
    if (languages.length === 0) ok = same(row.models);
    else {
      const covered = languages.filter((l) => row.models.some((m) => lists(m, l)) && modelsFor(row, l).every((m) => have.has(m.sha256)));
      const union = row.models.filter((m) => covered.some((l) => serves(m, l)));
      ok = covered.length >= 2 && same(union);
    }
  }
  if (!ok) return "models";
  return models.every((m) => chosen(m.sha256)) ? undefined : "notChosen";
}

/** The typed error of a detecting run that heard a language whose models it was not given (module docs), else `undefined`. */
export function detectedLanguageError(
  row: Pick<AnalyzerRow, "contribution" | "models">,
  language: string | undefined,
  models: ReadonlyArray<{ readonly sha256: string }>,
  e: { readonly code: string; readonly message?: string; readonly details?: unknown },
): FinError | undefined {
  if (language !== undefined || e.code !== "ANALYSIS_FAILED") return undefined;
  const d = (e.details ?? {}) as { stage?: unknown; reason?: unknown; model?: unknown };
  if (d.stage !== "model" || d.reason !== "missing" || typeof d.model !== "string") return undefined;
  const lacked = row.models.find((m) => m.id === d.model);
  const have = new Set(models.map((m) => m.sha256));
  if (lacked === undefined || have.has(lacked.sha256)) return undefined;
  const languages = languagesOf(row);
  const avail = languages.filter((l) => row.models.some((m) => lists(m, l)) && modelsFor(row, l).every((m) => have.has(m.sha256)));
  const detected = (lacked.languages ?? languages).filter((l) => !avail.includes(l));
  return finError(
    "ANALYSIS_LANGUAGE_NOT_CHOSEN",
    `the analysis detected ${detected.join(" or ") || "a language"}, whose models are not chosen on this server; chosen: ${avail.join(", ") || "none"}`,
    { detected, available: avail, model: lacked.id },
    PICKER_FIX,
  );
}
