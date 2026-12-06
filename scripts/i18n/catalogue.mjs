// check-i18n.mjs, the catalogue files under packages/i18n/messages/: the source language
// (`en/<area>.json`) and every translation (`<language tag>.json`). A translation is a
// translator's work that no build checks, so this gate does: a file not named after a language
// (I18N_BAD_LOCALE), a message that is not ICU (I18N_BAD_MESSAGE), a key the source language does
// not have (I18N_UNKNOWN_KEY), arguments that differ from the source message's (I18N_ARGUMENTS),
// an entry that is no entry (I18N_BAD_CATALOGUE), and in the source language a key without a
// description (I18N_NO_DESCRIPTION). The reading is the package's own (`@finisher/i18n/core`).
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { argumentsOf, isPseudoLocale, localeOfName, mergeAreas, readTranslation, SOURCE_LOCALE } from "@finisher/i18n/core";

export const MESSAGES = "packages/i18n/messages";

const escaped = (text) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
/** The line a file's text declares `key` on (1 when it cannot be found). */
export function lineOfKey(text, key) {
  const at = text.search(new RegExp(`${escaped(JSON.stringify(key))}\\s*:`));
  return at === -1 ? 1 : text.slice(0, at).split("\n").length;
}

/** `{ a: kind, b: kind }`, or `none`. */
const kinds = (args) => (Object.keys(args).length === 0 ? "none" : `{ ${Object.entries(args).map(([name, kind]) => `${name}: ${kind}`).join(", ")} }`);

/** Whether a translation's arguments are the source's: the same names, each of the source's kind or plain text. */
function sameArguments(source, here) {
  const names = Object.keys(source);
  return names.length === Object.keys(here).length && names.every((name) => here[name] === source[name] || here[name] === "text");
}

/** A file's JSON, or undefined after reporting that it is none. */
function parsed(text, path, findings) {
  try {
    return JSON.parse(text);
  } catch (e) {
    findings.push({ path, rule: "I18N_BAD_CATALOGUE", what: `not JSON: ${e.message}` });
    return undefined;
  }
}

/**
 * Reads the catalogue directory of the tree at `root`. `source` is the source language's messages
 * (null when its files cannot be merged: nothing else can be checked then), `where` each source
 * key's `{ path, line }`, `findings` each `{ path, line?, rule, what }`.
 */
export function readCatalogue(root) {
  const findings = [];
  const read = (path) => readFileSync(join(root, path), "utf8");
  const dir = `${MESSAGES}/${SOURCE_LOCALE}`;

  const areas = {};
  const where = new Map();
  for (const name of readdirSync(join(root, dir)).sort()) {
    const path = `${dir}/${name}`;
    if (!name.endsWith(".json")) {
      findings.push({ path, rule: "I18N_BAD_CATALOGUE", what: "not a catalogue: an area of the source language is <area>.json" });
      continue;
    }
    const text = read(path);
    const file = parsed(text, path, findings);
    if (file === undefined) continue;
    areas[`messages/${SOURCE_LOCALE}/${name}`] = file;
    for (const [key, entry] of Object.entries(file ?? {})) {
      const line = lineOfKey(text, key);
      where.set(key, { path, line });
      if (typeof entry?.description !== "string" || entry.description.trim() === "") findings.push({ path, line, rule: "I18N_NO_DESCRIPTION", what: `${JSON.stringify(key)} has no description for translators` });
    }
  }

  let source;
  try {
    source = mergeAreas(areas);
  } catch (e) {
    // A key in two areas, an entry without a message, a file that holds no entries: the package says which.
    return { source: null, where, findings: [{ path: dir, rule: "I18N_BAD_CATALOGUE", what: e.message }] };
  }
  const declared = new Map();
  for (const [key, message] of Object.entries(source)) {
    try {
      declared.set(key, argumentsOf(message));
    } catch (e) {
      findings.push({ ...where.get(key), rule: "I18N_BAD_MESSAGE", what: `${JSON.stringify(key)} is not an ICU message: ${e.message}` });
    }
  }

  const files = new Map([[SOURCE_LOCALE, `${SOURCE_LOCALE}/`]]);
  for (const entry of readdirSync(join(root, MESSAGES), { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1))) {
    const path = `${MESSAGES}/${entry.name}`;
    const bad = (what) => findings.push({ path, rule: "I18N_BAD_LOCALE", what });
    if (entry.isDirectory()) {
      if (entry.name !== SOURCE_LOCALE) bad(`a translation is one file, ${entry.name}.json; only the source language is a directory`);
      continue;
    }
    if (!entry.name.endsWith(".json")) {
      bad("not a catalogue: a translation is <language tag>.json");
      continue;
    }
    const name = entry.name.slice(0, -".json".length);
    const locale = localeOfName(name);
    if (locale === null || isPseudoLocale(locale)) {
      bad(locale === null ? `${JSON.stringify(name)} is not a language tag` : `${locale} is a pseudo-locale, made from the source language while running`);
      continue;
    }
    if (files.has(locale)) {
      bad(locale === SOURCE_LOCALE ? `${locale} is the source language, which is the directory ${SOURCE_LOCALE}/` : `a second file for ${locale} (${files.get(locale)})`);
      continue;
    }
    files.set(locale, entry.name);
    const text = read(path);
    const file = parsed(text, path, findings);
    if (file === undefined) continue;
    const at = (key) => ({ path, line: lineOfKey(text, key) });
    const messages = readTranslation(file, (key) => findings.push(key === "" ? { path, rule: "I18N_BAD_CATALOGUE", what: "not an object of entries" } : { ...at(key), rule: "I18N_BAD_CATALOGUE", what: `${JSON.stringify(key)} has no message` }));
    for (const [key, message] of Object.entries(messages)) {
      if (!Object.hasOwn(source, key)) {
        findings.push({ ...at(key), rule: "I18N_UNKNOWN_KEY", what: `${JSON.stringify(key)} is not a key of the source language` });
        continue;
      }
      let here;
      try {
        here = argumentsOf(message);
      } catch (e) {
        findings.push({ ...at(key), rule: "I18N_BAD_MESSAGE", what: `${JSON.stringify(key)} is not an ICU message: ${e.message}` });
        continue;
      }
      const theirs = declared.get(key);
      if (theirs !== undefined && !sameArguments(theirs, here)) {
        findings.push({ ...at(key), rule: "I18N_ARGUMENTS", what: `${JSON.stringify(key)} takes ${kinds(theirs)} in the source language, here ${kinds(here)}` });
      }
    }
  }
  return { source, where, declared, findings };
}
