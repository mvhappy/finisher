// Which language is shown: the fallback chain of a locale and the choice among the catalogues that exist.

/** The language every first-party message is written in, and the last of every fallback chain. */
export const SOURCE_LOCALE = "en";

/** Accented and expanded English. */
export const PSEUDO_EXPANDED = "en-XA";
/** English forced right to left. Its script is Arabic, so its direction is `rtl` like any such locale's. */
export const PSEUDO_RTL = "ar-XB";
export const PSEUDO_LOCALES: readonly string[] = [PSEUDO_EXPANDED, PSEUDO_RTL];

export const isPseudoLocale = (locale: string): boolean => PSEUDO_LOCALES.includes(locale);

/** The canonical form of a language tag (`pt-br` is `pt-BR`), or null when it is not one. */
export function canonicalLocale(tag: string): string | null {
  try {
    return Intl.getCanonicalLocales(tag)[0] ?? null;
  } catch {
    return null;
  }
}

/**
 * The languages that fall to another language, not to a shorter tag (CLDR's parent locales):
 * Bokmål and Nynorsk read a Norwegian catalogue, and a system set to Norwegian reads Bokmål.
 */
const LANGUAGE_PARENT: Readonly<Record<string, string>> = { nb: "no", nn: "no", no: "nb" };

/** The script a tag is most likely written in (`zh` is `Hans`, `zh-TW` is `Hant`), where the platform knows one. */
const likelyScript = (tag: string): string | undefined => new Intl.Locale(tag).maximize().script;

/**
 * A canonical locale and the catalogues it can read, nearest first. Beside the shorter tags it
 * names the forms with the likely script, so `zh-TW` reads `zh-Hant`: `zh-TW`, `zh-Hant-TW`,
 * `zh-Hant`. It never crosses scripts: a catalogue named by a language alone is in that
 * language's likely script, so it is read only by a locale of that script (`zh-CN`, `zh-Hans-CN`,
 * `zh-Hans`, `zh`), and a Traditional reader is not shown Simplified text. Regional parents
 * (`es-419` for `es-MX`) are not followed. Extensions (`-u-…`) and private use (`-x-…`) are not
 * part of a catalogue's name.
 */
function parents(locale: string): string[] {
  const { language, region, script, baseName } = new Intl.Locale(locale);
  const parts = baseName.split("-");
  const shorter = parts.map((_, i) => parts.slice(0, parts.length - i).join("-"));
  const likely = script ?? likelyScript(baseName);
  const scripted = likely === undefined ? [] : [...(region === undefined ? [] : [`${language}-${likely}-${region}`]), `${language}-${likely}`];
  const macro = LANGUAGE_PARENT[language];
  const bare = [language, ...(macro === undefined ? [] : [macro])];
  const sameScript = (tag: string): boolean => !bare.includes(tag) || likelyScript(tag) === likely;
  const all = [baseName, ...scripted, ...shorter, ...bare].filter(sameScript);
  const regional = (tag: string): boolean => region !== undefined && tag.split("-").includes(region);
  return [...new Set([...all.filter(regional), ...all.filter((tag) => !regional(tag))])];
}

/** Where a message is looked for, in order: the locale, its parents, then the source language (`pt-BR`, …, `pt`, `en`; `zh-TW`, …, `zh-Hant`, `en`). */
export function fallbackChain(locale: string, source: string): string[] {
  return [...new Set([...parents(canonicalLocale(locale) ?? source), source])];
}

/**
 * The locale to show for a person's preferences (the setting, or the system's languages, best first):
 * the first one that has a catalogue itself or through a parent, else the source language. A
 * regional form is kept (`pt-BR` over a `pt` catalogue), so numbers and dates are the region's.
 */
export function resolveLocale(preferences: readonly string[], available: readonly string[], source: string): string {
  for (const preference of preferences) {
    const locale = canonicalLocale(preference);
    if (locale !== null && parents(locale).some((tag) => available.includes(tag))) return locale;
  }
  return source;
}

/** Whether two canonical locales are forms of one language (`pt-BR` and `pt`). */
export const sameLanguage = (a: string, b: string): boolean => new Intl.Locale(a).language === new Intl.Locale(b).language;

/**
 * What `Intl` is asked for: the locale, then the source language. Without the second, a locale the
 * runtime has no data for is formatted by the machine's own. A pseudo-locale is the source
 * language written differently, so its numbers and dates are the source language's.
 */
export function formattingLocales(locale: string): string[] {
  return isPseudoLocale(locale) ? [SOURCE_LOCALE] : [...new Set([locale, SOURCE_LOCALE])];
}
