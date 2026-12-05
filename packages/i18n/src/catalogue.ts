// The shape of a catalogue file and what a message asks of its caller. Plain data in, plain data
// out: the client reads catalogues through its bundler, the generator and the gates from disk.
// An entry's `description` is for translators: nothing that runs in the app requires or reads it.
import { parse, TYPE, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";
import { canonicalLocale } from "./locale.ts";

/** A language's messages: key to ICU message. */
export type Catalogue = Readonly<Record<string, string>>;

/** The parser's options, the same wherever a message is read: `<` is text, not a tag. */
export const PARSE = { ignoreTag: true } as const;

/** Whether `value` is an object with named members: not null, not a list. */
export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/** The messages of an area file of the source language, `{ key: { message, description } }`. Throws on an entry without one. */
function readArea(file: unknown, name: string): Catalogue {
  if (!isRecord(file)) throw new Error(`I18N_BAD_CATALOGUE: ${name} is not an object of entries`);
  const out: Record<string, string> = {};
  for (const [key, entry] of Object.entries(file)) {
    if (!isRecord(entry) || typeof entry.message !== "string" || entry.message === "") throw new Error(`I18N_NO_MESSAGE "${key}": ${name}`);
    out[key] = entry.message;
  }
  return out;
}

/** The entries of `file` that have a message; `bad` hears the key of each that has none, and the empty key when `file` holds no entries at all. */
function messagesOf(file: unknown, messageOf: (entry: unknown) => unknown, bad: (key: string) => void): Catalogue {
  const out: Record<string, string> = {};
  if (!isRecord(file)) {
    bad("");
    return out;
  }
  for (const [key, entry] of Object.entries(file)) {
    const message = messageOf(entry);
    if (typeof message === "string" && message !== "") out[key] = message;
    else bad(key);
  }
  return out;
}

/**
 * Reads a translation file, `{ key: { message } }`, as it arrives while running. It is a
 * translator's work, not checked by this build: an entry without a message is left out (`bad`
 * hears its key), so that key alone falls back; a file that is no catalogue is an empty one
 * (`bad` hears the empty key).
 */
export const readTranslation = (file: unknown, bad: (key: string) => void): Catalogue => messagesOf(file, (entry) => (isRecord(entry) ? entry.message : undefined), bad);

/** Reads one language of a plugin's catalogue, `{ key: message }`, by the same rule: it is data from outside. */
export const readPluginMessages = (messages: unknown, bad: (key: string) => void): Catalogue => messagesOf(messages, (entry) => entry, bad);

/**
 * Merges the source language's area files (file name to content) into one catalogue. A key in two
 * files fails. For the generator and the gates: the running app loads the generated result.
 */
export function mergeAreas(areas: Readonly<Record<string, unknown>>): Catalogue {
  const out: Record<string, string> = {};
  const from = new Map<string, string>();
  for (const name of Object.keys(areas).sort()) {
    for (const [key, message] of Object.entries(readArea(areas[name], name))) {
      const first = from.get(key);
      if (first !== undefined) throw new Error(`I18N_DUPLICATE_KEY "${key}": ${first} and ${name}`);
      from.set(key, name);
      out[key] = message;
    }
  }
  return out;
}

/** The name a translation file gives its language, from its path: `…/messages/pt-BR.json` is `pt-BR`. */
export const localeNameOfFile = (path: string): string => path.slice(path.lastIndexOf("/") + 1).replace(/\.json$/, "");

/**
 * The locale a file name stands for, or null when it is not a language's name. A well-formed tag
 * is not enough: `readme` is one (a language subtag may be eight letters), but every language
 * that exists has two or three.
 */
export function localeOfName(name: string): string | null {
  const locale = canonicalLocale(name);
  return locale !== null && new Intl.Locale(locale).language.length <= 3 ? locale : null;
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
