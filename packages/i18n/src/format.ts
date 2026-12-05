// The one formatter for first-party and plugin catalogues: ICU messages, formatted while running.
// A catalogue is data (a plugin's arrives with its contributions), so nothing here is compiled
// ahead; a message is parsed the first time it is shown and kept.
import { parse, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";
import { IntlMessageFormat } from "intl-messageformat";
import { isRecord, localeNameOfFile, localeOfName, PARSE, readPluginMessages, readTranslation, type Catalogue } from "./catalogue.ts";
import { directionOf, type Direction } from "./direction.ts";
import { canonicalLocale, fallbackChain, formattingLocales, isPseudoLocale, PSEUDO_LOCALES, resolveLocale, sameLanguage, SOURCE_LOCALE } from "./locale.ts";
import { pseudoLocalize } from "./pseudo.ts";

/** What a message's argument can be given. */
export type MessageValue = string | number | Date;

/** The catalogues an i18n is made over. */
export interface CatalogueFiles {
  /** The source language's messages, loaded with the code. They are the build's own, so they are not checked here. */
  readonly source: Catalogue;
  /** One file per translation by path (`messages/<locale>.json`, as a bundler's glob import gives them), each loaded when its language is first shown. */
  readonly translations: Readonly<Record<string, () => Promise<unknown>>>;
}

/** A plugin's messages as served with its contributions: each locale's key-to-message map. */
export interface PluginCatalogue {
  /** The language the plugin was written in: where a key missing from the shown language is taken from. */
  readonly sourceLocale: string;
  readonly locales: Readonly<Record<string, Catalogue>>;
}

/**
 * Why something could not be shown as written. In every case the person sees the next language
 * of the chain, or nothing, and never a key.
 * - `missing`: the key is in no language of the chain (`locale` is the shown one).
 * - `syntax`: the message is not ICU.
 * - `values`: the message could not be formatted with the values given.
 * - `empty`: the entry has no message (the empty key: none of a plugin's entries could be read).
 * - `bad-file`: a translation file, or what a plugin gave as its catalogue, is not a catalogue (`locale` is empty for a plugin's).
 * - `bad-locale`: a translation file's name, or a plugin's locale, is not a language tag (`locale` is that name).
 * - `duplicate-locale`: a second translation file for a language, or a plugin's second tag for one (`locale` is its name).
 */
export type ProblemReason = "missing" | "syntax" | "values" | "empty" | "bad-file" | "bad-locale" | "duplicate-locale";

export interface I18nOptions {
  /**
   * Hears of each problem once: the plugin's namespace (null for first-party), the key (empty when
   * the problem is a whole file's or catalogue's), the locale and the reason.
   */
  readonly onProblem?: (namespace: string | null, key: string, locale: string, reason: ProblemReason) => void;
}

/** What is shown now. A new object whenever the language or a catalogue changes; the same one until then. */
export interface I18nSnapshot {
  readonly locale: string;
  readonly direction: Direction;
  readonly revision: number;
}

/** The argument list of `t` for a key whose arguments are `A` (`null`: none). */
type Values<A> = A extends null ? [] : [values: A];

/** `M` maps each first-party key to its arguments (the generated `Messages`). */
export interface I18n<M> {
  /** The locales that have a catalogue, the source language first. `pseudo` adds the pseudo-locales. */
  availableLocales(options?: { pseudo?: boolean }): readonly string[];
  /**
   * Shows the first of the preferred locales that has a catalogue (the source language if none has),
   * loading what it needs first. Subscribers hear of the change; nothing is reloaded.
   */
  setLocale(preferred: string | readonly string[]): Promise<void>;
  /** `subscribe` and `getSnapshot` are the pair React's `useSyncExternalStore` takes. */
  subscribe(listener: () => void): () => void;
  getSnapshot(): I18nSnapshot;
  /** A first-party message in the shown language. Empty when no language of the chain can show it. */
  t<K extends keyof M & string>(key: K, ...values: Values<M[K]>): string;
  /**
   * Adds or replaces the catalogue of each namespace given, and takes away those given as null.
   * However many, subscribers hear of one change. A plugin's catalogue is data from outside: one
   * that is no catalogue is left out and reported (`bad-file`), what the namespace had stays, and
   * the others are set. Nothing a plugin gives makes this throw.
   */
  setPluginCatalogues(changes: Readonly<Record<string, PluginCatalogue | null>>): void;
  /**
   * A plugin's message: the shown language, its parents, then the plugin's source language. Empty
   * when the plugin has the key in none of them; the key itself is never shown.
   */
  tPlugin(namespace: string, key: string, values?: Readonly<Record<string, MessageValue>>): string;
}

/** One namespace's catalogues by locale, and the language they fall back to. */
interface Namespace {
  readonly sourceLocale: string;
  readonly locales: Map<string, Catalogue>;
}

const own = (catalogue: Catalogue | undefined, key: string): string | undefined => (catalogue !== undefined && Object.hasOwn(catalogue, key) ? catalogue[key] : undefined);

export function createI18n<M>(files: CatalogueFiles, { onProblem }: I18nOptions = {}): I18n<M> {
  /** What has been reported, by namespace: a problem is heard of once, not at every render. */
  const reported = new Map<string | null, Set<string>>();
  function problem(namespace: string | null, key: string, locale: string, reason: ProblemReason): void {
    if (onProblem === undefined) return;
    const seen = reported.get(namespace) ?? new Set();
    reported.set(namespace, seen);
    const id = JSON.stringify([key, locale, reason]);
    if (seen.has(id)) return;
    seen.add(id);
    onProblem(namespace, key, locale, reason);
  }

  const firstParty: Namespace = { sourceLocale: SOURCE_LOCALE, locales: new Map([[SOURCE_LOCALE, files.source]]) };
  // Which languages exist is which files exist. A file that is not a language's is left out and
  // reported: a stray file must not stop the app from loading.
  const loaders = new Map<string, () => Promise<unknown>>();
  for (const path of Object.keys(files.translations).sort()) {
    const name = localeNameOfFile(path);
    const locale = localeOfName(name);
    if (locale === null) problem(null, "", name, "bad-locale");
    else if (locale === SOURCE_LOCALE || loaders.has(locale)) problem(null, "", name, "duplicate-locale");
    else loaders.set(locale, files.translations[path] as () => Promise<unknown>);
  }
  const available: readonly string[] = [SOURCE_LOCALE, ...[...loaders.keys()].sort()];
  const plugins = new Map<string, Namespace>();
  const listeners = new Set<() => void>();
  /** Parsed messages by namespace (null: first-party), then catalogue locale and key; null for a message that is not ICU. */
  const formats = new Map<string | null, Map<string, IntlMessageFormat | null>>();
  let snapshot: I18nSnapshot = { locale: SOURCE_LOCALE, direction: directionOf(SOURCE_LOCALE), revision: 0 };
  let asked = 0;

  function changed(locale: string): void {
    snapshot = { locale, direction: directionOf(locale), revision: snapshot.revision + 1 };
    for (const listener of [...listeners]) listener();
  }

  /** The message of one catalogue, ready to format in the shown language; null when it is not ICU. */
  function formatOf(id: string | null, key: string, locale: string, message: string): IntlMessageFormat | null {
    const kept = formats.get(id) ?? new Map<string, IntlMessageFormat | null>();
    formats.set(id, kept);
    const cacheKey = `${locale}\u0000${key}`;
    let format = kept.get(cacheKey);
    if (format === undefined) {
      const shown = snapshot.locale;
      let parsed: MessageFormatElement[] | null = null;
      try {
        parsed = parse(message, PARSE);
      } catch {
        problem(id, key, locale, "syntax");
      }
      // A message taken from another language is written by that language's rules; one from a
      // parent of the shown locale keeps the region's (`pt` shown as `pt-BR`). A pseudo-locale
      // rewrites the words of the catalogue it reads and keeps that catalogue's rules.
      const rules = !isPseudoLocale(shown) && sameLanguage(locale, shown) ? shown : locale;
      format = parsed === null ? null : new IntlMessageFormat(isPseudoLocale(shown) ? pseudoLocalize(shown, parsed) : parsed, formattingLocales(rules));
      kept.set(cacheKey, format);
    }
    return format;
  }

  function render(id: string | null, namespace: Namespace | undefined, key: string, values: Readonly<Record<string, MessageValue>> | undefined): string {
    const shown = snapshot.locale;
    let found = false;
    const chain = namespace === undefined ? [] : isPseudoLocale(shown) ? [namespace.sourceLocale] : fallbackChain(shown, namespace.sourceLocale);
    for (const locale of chain) {
      const message = own(namespace?.locales.get(locale), key);
      if (message === undefined) continue;
      found = true;
      const format = formatOf(id, key, locale, message);
      if (format === null) continue;
      // The one place a failure is expected and caught: the formatter refusing this message with
      // these values. The next language has the words. Anything thrown elsewhere is a bug, and is not caught.
      try {
        return String(format.format(values));
      } catch {
        problem(id, key, locale, "values");
      }
    }
    if (!found) problem(id, key, shown, "missing");
    return "";
  }

  /**
   * A plugin's catalogue as this formatter keeps it: tags canonical, entries that are messages.
   * Of two tags that are one language (`pt-BR`, `pt-br`) the first is kept.
   */
  function readPlugin(id: string, catalogue: { readonly sourceLocale?: unknown; readonly locales: Record<string, unknown> }): Namespace {
    const given = typeof catalogue.sourceLocale === "string" ? catalogue.sourceLocale : "";
    const sourceLocale = canonicalLocale(given);
    if (sourceLocale === null) problem(id, "", given, "bad-locale");
    const locales = new Map<string, Catalogue>();
    for (const [tag, messages] of Object.entries(catalogue.locales)) {
      const locale = canonicalLocale(tag);
      if (locale === null) problem(id, "", tag, "bad-locale");
      else if (locales.has(locale)) problem(id, "", tag, "duplicate-locale");
      else locales.set(locale, readPluginMessages(messages, (key) => problem(id, key, locale, "empty")));
    }
    return { sourceLocale: sourceLocale ?? SOURCE_LOCALE, locales };
  }

  return {
    availableLocales: ({ pseudo = false } = {}) => (pseudo ? [...available, ...PSEUDO_LOCALES] : available),
    async setLocale(preferred) {
      const preferences = typeof preferred === "string" ? [preferred] : preferred;
      const first = canonicalLocale(preferences[0] ?? "");
      const locale = first !== null && isPseudoLocale(first) ? first : resolveLocale(preferences, available, SOURCE_LOCALE);
      const mine = ++asked;
      const missing = isPseudoLocale(locale) ? [] : fallbackChain(locale, SOURCE_LOCALE).filter((tag) => loaders.has(tag) && !firstParty.locales.has(tag));
      const loaded = await Promise.all(missing.map(async (tag) => [tag, await (loaders.get(tag) as () => Promise<unknown>)()] as const));
      for (const [tag, file] of loaded) {
        // Two calls may have loaded the same file: the first to arrive is kept.
        if (!firstParty.locales.has(tag)) firstParty.locales.set(tag, readTranslation(file, (key) => problem(null, key, tag, key === "" ? "bad-file" : "empty")));
      }
      // A later call decides what is shown; this one only kept what it loaded.
      if (mine !== asked || locale === snapshot.locale) return;
      formats.clear();
      changed(locale);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    getSnapshot: () => snapshot,
    t: (key, ...values) => render(null, firstParty, key, values[0] as Readonly<Record<string, MessageValue>> | undefined),
    setPluginCatalogues(changes) {
      const names = Object.keys(changes);
      for (const id of names) {
        // What a plugin gives is read as data, whatever the type says.
        const catalogue: unknown = changes[id];
        const gone = catalogue === null || catalogue === undefined;
        const { locales } = isRecord(catalogue) ? catalogue : {};
        if (!gone && !isRecord(locales)) {
          problem(id, "", "", "bad-file");
          continue;
        }
        // Only what this namespace had parsed and reported is forgotten; the others keep theirs.
        formats.delete(id);
        reported.delete(id);
        if (gone || !isRecord(catalogue) || !isRecord(locales)) plugins.delete(id);
        else plugins.set(id, readPlugin(id, { sourceLocale: catalogue.sourceLocale, locales }));
      }
      if (names.length > 0) changed(snapshot.locale);
    },
    tPlugin: (namespace, key, values) => render(namespace, plugins.get(namespace), key, values),
  };
}
