// The pseudo-locales of visual QA, made from the source language while running and never stored:
// `en-XA` (accented, 40 % longer) shows literals and truncation, `ar-XB` (forced right to left)
// shows physical layout. Only a message's words change; its arguments and their rules stay.
import { TYPE, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";

/** Accented and expanded English. */
export const PSEUDO_EXPANDED = "en-XA";
/** English forced right to left. Its script is Arabic, so its direction is `rtl` like any such locale's. */
export const PSEUDO_RTL = "ar-XB";
export const PSEUDO_LOCALES: readonly string[] = [PSEUDO_EXPANDED, PSEUDO_RTL];

export const isPseudoLocale = (locale: string): boolean => PSEUDO_LOCALES.includes(locale);

/** How much longer `en-XA` makes the words: the room a layout must have for a real translation. */
const EXPANSION = 0.4;

const PLAIN = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ACCENTED = "åƀçðéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýžÅƁÇÐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ";
const ACCENTS = new Map([...PLAIN].map((letter, i) => [letter, ACCENTED[i] as string]));

/** Accents every letter and repeats vowels (any letter, in a run without vowels) until the run is 40 % longer. */
function expand(text: string): string {
  const chars = [...text];
  const letters = chars.flatMap((char, i) => (ACCENTS.has(char) ? [i] : []));
  const vowels = letters.filter((i) => /[aeiou]/i.test(chars[i] as string));
  const stretched = vowels.length > 0 ? vowels : letters;
  const repeats = new Map<number, number>();
  for (let n = 0; n < Math.ceil(text.length * EXPANSION); n++) {
    const at = stretched[n % stretched.length] as number;
    repeats.set(at, (repeats.get(at) ?? 0) + 1);
  }
  return chars.map((char, i) => (ACCENTS.get(char) ?? char).repeat(1 + (repeats.get(i) ?? 0))).join("");
}

/** A run of words between RLO and PDF: laid out right to left whatever its letters are. */
const forceRtl = (text: string): string => `\u202E${text}\u202C`;

const hasLetters = (text: string): boolean => /\p{L}/u.test(text);

/** The message with every run of words rewritten; arguments, plural and select rules are kept as they are. */
function rewrite(elements: readonly MessageFormatElement[], words: (text: string) => string): MessageFormatElement[] {
  return elements.map((element) => {
    if (element.type === TYPE.literal) return hasLetters(element.value) ? { ...element, value: words(element.value) } : element;
    if (element.type === TYPE.plural || element.type === TYPE.select) {
      const options = Object.fromEntries(Object.entries(element.options).map(([name, option]) => [name, { ...option, value: rewrite(option.value, words) }]));
      return { ...element, options };
    }
    return element;
  });
}

/** A parsed source-language message as the pseudo-locale shows it. `en-XA` also brackets the whole message. */
export function pseudoLocalize(locale: string, message: readonly MessageFormatElement[]): MessageFormatElement[] {
  if (locale === PSEUDO_RTL) return rewrite(message, forceRtl);
  return [{ type: TYPE.literal, value: "[" }, ...rewrite(message, expand), { type: TYPE.literal, value: "]" }];
}
