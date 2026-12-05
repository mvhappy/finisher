import { createI18n, type I18n } from "../../src/index.ts";

/** The keys of `test/fixtures/messages/en/*.json` with their arguments. */
export interface FixtureMessages {
  greeting: { name: string | number };
  "export.title": null;
  "clips.count": { count: number };
  "clips.kind": { kind: string };
  "clips.moved": { who: string | number; count: number; kind: string; track: string | number };
}

/**
 * An i18n over the fixture tree, read as the shipped one is: `en/<area>.json` is the source
 * language, and every other `<locale>.json` in the directory is a translation.
 */
export function fixtureI18n(): I18n<FixtureMessages> {
  return createI18n<FixtureMessages>({
    source: import.meta.glob("../fixtures/messages/en/*.json", { eager: true, import: "default" }),
    translations: import.meta.glob("../fixtures/messages/*.json", { import: "default" }),
  });
}
