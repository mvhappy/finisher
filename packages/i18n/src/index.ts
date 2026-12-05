// The shipped catalogues, and the one module here that needs a bundler. Which languages exist is
// the content of `messages/`: `en/<area>.json` is the source language, generated into
// `generated/source.ts` and loaded with the code; every other `<locale>.json` is a translation
// the bundler puts in a chunk of its own, loaded when its language is first shown. Adding a
// language is adding its file; nothing lists them. Everything else is `@finisher/i18n/core`.
import { createI18n, type I18n, type I18nOptions } from "./format.ts";
import type { Messages } from "./generated/keys.ts";
import { SOURCE_MESSAGES } from "./generated/source.ts";

export type { MessageKey, Messages } from "./generated/keys.ts";

/**
 * The i18n of the shipped catalogues. An app makes it once, where it starts, and gives it the
 * place its problems are reported (`onProblem`), so a missing or broken message is seen by someone.
 */
export function shippedI18n(options?: I18nOptions): I18n<Messages> {
  return createI18n<Messages>({ source: SOURCE_MESSAGES, translations: import.meta.glob("../messages/*.json", { import: "default" }) }, options);
}
