// The pseudo-locales of visual QA, made from the source language while running and never stored:
// `en-XA` (accented, 40 % longer) shows literals and truncation, `ar-XB` (forced right to left)
// shows physical layout. Only a message's words change; its arguments and their rules stay.
import { TYPE, type MessageFormatElement } from "@formatjs/icu-messageformat-parser";
import { PSEUDO_RTL } from "./locale.ts";

/** How much longer `en-XA` makes a message's own text: the room a layout must have for a real translation. */
const EXPANSION = 0.4;

const PLAIN = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ACCENTED = "åƀçðéƒĝĥîĵķļɱñöþǫŕšţûṽŵẋýžÅƁÇÐÉƑĜĤÎĴĶĻṀÑÖÞǪŔŠŢÛṼŴẊÝŽ";
const ACCENTS = new Map([...PLAIN].map((letter, i) => [letter, ACCENTED[i] as string]));

const hasLetters = (text: string): boolean => /\p{L}/u.test(text);

/**
 * A run of words made `extra` characters longer: every English letter accented, and the vowels
 * repeated in turn. Where there is no English vowel (another alphabet), every letter takes a turn.
 */
function lengthen(text: string, extra: number): string {
  const chars = [...text];
  const letters = chars.flatMap((char, i) => (hasLetters(char) ? [i] : []));
  const vowels = letters.filter((i) => /^[aeiou]$/i.test(chars[i] ?? ""));
  const stretched = vowels.length > 0 ? vowels : letters;
  const times = new Map(stretched.map((at, turn) => [at, 1 + Math.floor(extra / stretched.length) + (turn < extra % stretched.length ? 1 : 0)]));
  return chars.map((char, i) => (ACCENTS.get(char) ?? char).repeat(times.get(i) ?? 1)).join("");
}

/**
 * The literal runs of one sequence, 40 % longer together. A run without letters (" – ", ")") has
 * nothing to stretch, so the first run of words carries its share too.
 */
function expand(runs: readonly string[]): string[] {
  const share = (text: string): number => (hasLetters(text) ? Math.ceil(text.length * EXPANSION) : 0);
  const owed = Math.ceil(runs.reduce((sum, text) => sum + text.length, 0) * EXPANSION);
  const rest = Math.max(0, owed - runs.reduce((sum, text) => sum + share(text), 0));
  const first = runs.findIndex(hasLetters);
  return runs.map((text, i) => (hasLetters(text) ? lengthen(text, share(text) + (i === first ? rest : 0)) : text));
}

/** Each run of words between RLO and PDF: laid out right to left whatever its letters are. */
const forceRtl = (runs: readonly string[]): string[] => runs.map((text) => (hasLetters(text) ? `‮${text}‬` : text));

/**
 * The message with its words rewritten, one sequence at a time: the message itself, then each
 * plural or select option (one of them is shown, with the text around it). Arguments, plural and
 * select rules are kept as they are.
 */
function rewrite(elements: readonly MessageFormatElement[], words: (runs: readonly string[]) => string[]): MessageFormatElement[] {
  const rewritten = words(elements.flatMap((element) => (element.type === TYPE.literal ? [element.value] : [])));
  let run = 0;
  return elements.map((element) => {
    if (element.type === TYPE.literal) return { ...element, value: rewritten[run++] ?? element.value };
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
