// Which language is shown: the fallback chain of a locale and the choice among the catalogues that exist.

/** The canonical form of a language tag (`pt-br` is `pt-BR`), or null when it is not one. */
export function canonicalLocale(tag: string): string | null {
  try {
    return Intl.getCanonicalLocales(tag)[0] ?? null;
  } catch {
    return null;
  }
}

/** A locale and its parents, nearest first: `zh-Hant-TW`, `zh-Hant`, `zh`. */
function parents(locale: string): string[] {
  const parts = locale.split("-");
  // A private-use tail (`-x-…`) and a single-letter extension are not a parent on their own.
  return parts.map((_, i) => parts.slice(0, parts.length - i)).filter((p) => (p.at(-1) as string).length > 1).map((p) => p.join("-"));
}

/** Where a message is looked for, in order: the locale, its parents, then the source language (`pt-BR`, `pt`, `en`). */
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
