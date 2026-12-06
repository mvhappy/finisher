// The document's direction comes from the locale, so a right-to-left language needs no layout change.

export type Direction = "ltr" | "rtl";

/** The scripts written right to left that a locale can name or imply. */
const RTL_SCRIPTS = new Set(["Adlm", "Arab", "Hebr", "Mand", "Nkoo", "Rohg", "Samr", "Syrc", "Thaa"]);

/** The direction of a locale's script: the script it names, or the likely one of its language and region. */
export function directionOf(locale: string): Direction {
  let script: string | undefined;
  try {
    script = new Intl.Locale(locale).maximize().script;
  } catch {
    return "ltr";
  }
  return script !== undefined && RTL_SCRIPTS.has(script) ? "rtl" : "ltr";
}
