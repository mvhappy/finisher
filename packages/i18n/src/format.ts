// The one formatter for first-party and plugin catalogues: ICU messages, formatted while running.
// A catalogue is data (a plugin's arrives with its contributions), so nothing here is compiled
// ahead; a message is parsed the first time it is shown and kept.
import { parse } from "@formatjs/icu-messageformat-parser";
import { IntlMessageFormat } from "intl-messageformat";
import { localeOfFile, mergeAreas, PARSE, readCatalogue, type Catalogue } from "./catalogue.ts";
import { directionOf, type Direction } from "./direction.ts";
import { canonicalLocale, fallbackChain, resolveLocale } from "./locale.ts";
import { isPseudoLocale, PSEUDO_LOCALES, pseudoLocalize } from "./pseudo.ts";

/** The language every first-party message is written in, and the last of every fallback chain. */
export const SOURCE_LOCALE = "en";

/** What a message's argument can be given. */
export type MessageValue = string | number | Date;

/** The catalogue files as a bundler's glob import gives them, by path. */
export interface CatalogueFiles {
  /** The source language's area files (`messages/en/<area>.json`), loaded with the code. */
  readonly source: Readonly<Record<string, unknown>>;
  /** One file per translation (`messages/<locale>.json`), each loaded when its language is first shown. */
  readonly translations: Readonly<Record<string, () => Promise<unknown>>>;
}

/** A plugin's messages as served with its contributions: each locale's key-to-message map. */
export interface PluginCatalogue {
  /** The language the plugin was written in: where a key missing from the shown language is taken from. */
  readonly sourceLocale: string;
  readonly locales: Readonly<Record<string, Catalogue>>;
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
  /** A first-party message in the shown language. */
  t<K extends keyof M & string>(key: K, ...values: Values<M[K]>): string;
  /** Adds or replaces a plugin's catalogue under its namespace. */
  addPluginCatalogue(namespace: string, catalogue: PluginCatalogue): void;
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

export function createI18n<M>(files: CatalogueFiles): I18n<M> {
  const firstParty: Namespace = { sourceLocale: SOURCE_LOCALE, locales: new Map([[SOURCE_LOCALE, mergeAreas(files.source)]]) };
  const loaders = new Map<string, () => Promise<unknown>>();
  for (const [path, load] of Object.entries(files.translations)) {
    const locale = localeOfFile(path);
    if (locale === SOURCE_LOCALE || loaders.has(locale)) throw new Error(`I18N_DUPLICATE_LOCALE ${locale}: ${path}`);
    loaders.set(locale, load);
  }
  const available: readonly string[] = [SOURCE_LOCALE, ...[...loaders.keys()].sort()];
  const plugins = new Map<string, Namespace>();
  const listeners = new Set<() => void>();
  /** Parsed messages by namespace, catalogue locale, shown locale and key. Emptied when what is shown changes. */
  const formats = new Map<string, IntlMessageFormat>();
  let snapshot: I18nSnapshot = { locale: SOURCE_LOCALE, direction: directionOf(SOURCE_LOCALE), revision: 0 };
  let asked = 0;

  function changed(locale: string): void {
    formats.clear();
    snapshot = { locale, direction: directionOf(locale), revision: snapshot.revision + 1 };
    for (const listener of [...listeners]) listener();
  }

  function render(id: string, namespace: Namespace | undefined, key: string, values: Readonly<Record<string, MessageValue>> | undefined): string {
    if (namespace === undefined) return "";
    const shown = snapshot.locale;
    const pseudo = isPseudoLocale(shown);
    const source = namespace.sourceLocale;
    const chain = pseudo ? [source] : fallbackChain(shown, source);
    for (const [at, locale] of chain.entries()) {
      const message = own(namespace.locales.get(locale), key);
      if (message === undefined) continue;
      const cacheKey = `${id}\u0000${locale}\u0000${key}`;
      try {
        let format = formats.get(cacheKey);
        if (format === undefined) {
          // A message found only in the source language is written by that language's rules.
          const rules = pseudo || (at === chain.length - 1 && chain.length > 1 && !shown.startsWith(source)) ? source : shown;
          const parsed = parse(message, PARSE);
          format = new IntlMessageFormat(pseudo ? pseudoLocalize(shown, parsed) : parsed, rules);
          formats.set(cacheKey, format);
        }
        return String(format.format(values));
      } catch {
        // A message that does not parse or lacks a value: the next language has the words.
      }
    }
    return "";
  }

  return {
    availableLocales: ({ pseudo = false } = {}) => (pseudo ? [...available, ...PSEUDO_LOCALES] : available),
    async setLocale(preferred) {
      const preferences = typeof preferred === "string" ? [preferred] : preferred;
      const first = canonicalLocale(preferences[0] ?? "");
      const locale = first !== null && isPseudoLocale(first) ? first : resolveLocale(preferences, available, SOURCE_LOCALE);
      const mine = ++asked;
      const missing = isPseudoLocale(locale) ? [] : fallbackChain(locale, SOURCE_LOCALE).filter((tag) => loaders.has(tag) && !firstParty.locales.has(tag));
      const loaded = await Promise.all(missing.map(async (tag) => [tag, readCatalogue(await (loaders.get(tag) as () => Promise<unknown>)(), tag)] as const));
      for (const [tag, catalogue] of loaded) firstParty.locales.set(tag, catalogue);
      // A later call decides what is shown; this one only kept what it loaded.
      if (mine === asked && locale !== snapshot.locale) changed(locale);
    },
    subscribe(listener) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    getSnapshot: () => snapshot,
    t: (key, ...values) => render("", firstParty, key, values[0] as Readonly<Record<string, MessageValue>> | undefined),
    addPluginCatalogue(namespace, catalogue) {
      plugins.set(namespace, { sourceLocale: catalogue.sourceLocale, locales: new Map(Object.entries(catalogue.locales)) });
      changed(snapshot.locale);
    },
    tPlugin: (namespace, key, values) => render(`plugin ${namespace}`, plugins.get(namespace), key, values),
  };
}
