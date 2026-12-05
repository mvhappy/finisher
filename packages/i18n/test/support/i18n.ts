import { createI18n, mergeAreas, type CatalogueFiles, type I18n, type I18nOptions, type ProblemReason } from "../../src/core.ts";

/** The keys of `test/fixtures/messages/en/*.json` with their arguments. */
export interface FixtureMessages {
  greeting: { name: string | number };
  "export.title": null;
  "clips.count": { count: number };
  "clips.kind": { kind: string };
  "clips.range": { from: string | number; to: string | number; count: string | number };
  "clips.moved": { who: string | number; count: number; kind: string; track: string | number };
}

/** The fixture tree read as the shipped one is: `en/<area>.json` is the source language, every other `<locale>.json` a translation. */
function fixtureFiles(): CatalogueFiles {
  return {
    source: mergeAreas(import.meta.glob("../fixtures/messages/en/*.json", { eager: true, import: "default" })),
    translations: import.meta.glob("../fixtures/messages/*.json", { import: "default" }),
  };
}

/** An i18n over the fixture tree, read as the shipped one is. `translations` replaces the tree's own. */
export function fixtureI18n(options: I18nOptions & { translations?: CatalogueFiles["translations"] } = {}): I18n<FixtureMessages> {
  const { translations, ...rest } = options;
  const files = fixtureFiles();
  return createI18n<FixtureMessages>(translations === undefined ? files : { ...files, translations }, rest);
}

/** A translation file's content from its messages, as its loader gives it. */
export const translation = (messages: Readonly<Record<string, string>>): Record<string, { message: string }> =>
  Object.fromEntries(Object.entries(messages).map(([key, message]) => [key, { message }]));

/** Collects what an i18n reports, one row per call: namespace, key, locale, reason. */
export function problemLog(): { rows: [string | null, string, string, ProblemReason][]; onProblem: NonNullable<I18nOptions["onProblem"]> } {
  const rows: [string | null, string, string, ProblemReason][] = [];
  return { rows, onProblem: (...row) => void rows.push(row) };
}
