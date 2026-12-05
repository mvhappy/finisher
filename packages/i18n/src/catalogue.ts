// The shape of a catalogue file and what a message asks of its caller. Plain data in, plain data
// out: the client reads catalogues through its bundler, the generator and the gates from disk.
import { parse, TYPE, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";
import { canonicalLocale } from "./locale.ts";

/** A language's messages: key to ICU message. */
export type Catalogue = Readonly<Record<string, string>>;

/** The parser's options, the same wherever a message is read: `<` is text, not a tag. */
export const PARSE = { ignoreTag: true } as const;

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/**
 * Reads a catalogue file, `{ key: { message, description } }`. The description is for translators,
 * so the source language must carry it (`described`); a translation may leave it out.
 */
export function readCatalogue(file: unknown, name: string, { described = false } = {}): Catalogue {
  if (!isRecord(file)) throw new Error(`I18N_BAD_CATALOGUE: ${name} is not an object of entries`);
  const out: Record<string, string> = {};
  for (const [key, entry] of Object.entries(file)) {
    if (!isRecord(entry) || typeof entry.message !== "string" || entry.message === "") throw new Error(`I18N_NO_MESSAGE "${key}": ${name}`);
    if (described && (typeof entry.description !== "string" || entry.description.trim() === "")) throw new Error(`I18N_NO_DESCRIPTION "${key}": ${name}`);
    out[key] = entry.message;
  }
  return out;
}

/** Merges the source language's area files (file name to content) into one catalogue. A key in two files fails. */
export function mergeAreas(areas: Readonly<Record<string, unknown>>): Catalogue {
  const out: Record<string, string> = {};
  const from = new Map<string, string>();
  for (const name of Object.keys(areas).sort()) {
    for (const [key, message] of Object.entries(readCatalogue(areas[name], name, { described: true }))) {
      const first = from.get(key);
      if (first !== undefined) throw new Error(`I18N_DUPLICATE_KEY "${key}": ${first} and ${name}`);
      from.set(key, name);
      out[key] = message;
    }
  }
  return out;
}

/** The locale a translation file is for, from its path: `…/messages/pt-BR.json` is `pt-BR`. */
export function localeOfFile(path: string): string {
  const locale = canonicalLocale((path.split("/").at(-1) as string).replace(/\.json$/, ""));
  if (locale === null) throw new Error(`I18N_BAD_LOCALE: ${path} is not named after a language tag`);
  return locale;
}

/** What an argument must be: a number (plural, number), a date (date, time), a select's word, or any text. */
export type ArgumentKind = "number" | "date" | "select" | "text";

const KIND: Partial<Record<TYPE, ArgumentKind>> = {
  [TYPE.argument]: "text",
  [TYPE.number]: "number",
  [TYPE.plural]: "number",
  [TYPE.date]: "date",
  [TYPE.time]: "date",
  [TYPE.select]: "select",
};
/** When a name is used twice, the narrower use decides. */
const NARROWER: readonly ArgumentKind[] = ["number", "date", "select", "text"];

/** The arguments an ICU message takes, by name, sorted. Throws on a message that does not parse. */
export function argumentsOf(message: string): Record<string, ArgumentKind> {
  const found = new Map<string, ArgumentKind>();
  const visit = (elements: readonly MessageFormatElement[]): void => {
    for (const element of elements) {
      if (element.type === TYPE.literal || element.type === TYPE.pound) continue;
      const kind = KIND[element.type];
      if (kind !== undefined) {
        const before = found.get(element.value);
        if (before === undefined || NARROWER.indexOf(kind) < NARROWER.indexOf(before)) found.set(element.value, kind);
      }
      if (element.type === TYPE.plural || element.type === TYPE.select) for (const option of Object.values(element.options)) visit(option.value);
    }
  };
  visit(parse(message, PARSE));
  return Object.fromEntries([...found].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
}
