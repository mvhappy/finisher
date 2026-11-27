// The analysis test hooks (plan 8C Decision 24; Task 21): until a language passes the speech
// quality gate, the bundled `@finisher/speech` analyzer lists none (`appliesTo.languages: []`),
// so every analysis is `ANALYSIS_LANGUAGE_UNSUPPORTED`. Unit tests, e2e and the gate itself
// enable languages with `FIN_TEST_SPEECH_LANGUAGES` (comma-separated tags out of the six the
// analyzer knows: `en uk de es fr pt`). It is read here only, and only in a test-hooks build of
// fin-node (`testHooks`); a release build never reads it. `scripts/check-test-hooks.mjs` fails a
// read of the variable anywhere else under `apps/*/src`, and of any `FIN_TEST_*` elsewhere under
// `apps/finisherd/src/analysis/`. A bad value refuses start: a warning in a test run would leave
// the test failing for an unrelated-looking reason.
import { testHooks } from "@finisher/fin-node";
import type { AnalyzerRow, AnalyzerSource } from "./choose.ts";

/** The variable (test-hooks builds only); not exported, so no other module can read it by name. */
const SPEECH_LANGUAGES_ENV = "FIN_TEST_SPEECH_LANGUAGES";
/** The bundled plugin whose analyzers the hook widens. */
export const SPEECH_PLUGIN = "@finisher/speech";
/** The tags the speech analyzer knows (fin-analyze's six; Task 12). */
export const SPEECH_TAGS: ReadonlyArray<string> = ["en", "uk", "de", "es", "fr", "pt"];

/** The languages `value` enables: `undefined` when unset; throws on an empty or unknown tag. */
export function testSpeechLanguages(value: string | undefined): ReadonlyArray<string> | undefined {
  if (value === undefined) return undefined;
  const tags = value.split(",").map((t) => t.trim());
  const bad = tags.filter((t) => !SPEECH_TAGS.includes(t));
  if (tags.length === 0 || bad.length > 0)
    throw new Error(`${SPEECH_LANGUAGES_ENV}=${JSON.stringify(value)}: name languages out of ${SPEECH_TAGS.join(", ")} separated by commas (not ${bad.map((b) => JSON.stringify(b)).join(", ")})`);
  return [...new Set(tags)];
}

/** `row` with `languages` in place of its listed ones, when it is a bundled speech analyzer. */
const widened = (row: AnalyzerRow, languages: ReadonlyArray<string>): AnalyzerRow =>
  row.plugin.bundled && row.plugin.id === SPEECH_PLUGIN
    ? { ...row, contribution: { ...row.contribution, appliesTo: { ...row.contribution.appliesTo, languages: [...languages] } } }
    : row;

/**
 * `source`, with the bundled speech analyzers' languages replaced by the hook's in a test-hooks
 * build where `FIN_TEST_SPEECH_LANGUAGES` is set; otherwise `source` itself. Read once, at start.
 */
export function withTestLanguages(source: AnalyzerSource, env: NodeJS.ProcessEnv = process.env, build: { readonly testHooks: boolean } = { testHooks: testHooks !== undefined }): AnalyzerSource {
  if (!build.testHooks) return source;
  const languages = testSpeechLanguages(env[SPEECH_LANGUAGES_ENV]);
  if (languages === undefined) return source;
  return (projectId) => source(projectId).map((r) => widened(r, languages));
}
