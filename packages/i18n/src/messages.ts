// The shipped catalogues. Which languages exist is the content of `messages/`, read by the
// bundler: `en/<area>.json` is the source language and comes with the code; every other
// `<locale>.json` is a translation in a chunk of its own, loaded when its language is first shown.
// Adding a language is adding its file; nothing lists them.
import { createI18n } from "./format.ts";
import type { Messages } from "./generated/keys.ts";

export const i18n = createI18n<Messages>({
  source: import.meta.glob("../messages/en/*.json", { eager: true, import: "default" }),
  translations: import.meta.glob("../messages/*.json", { import: "default" }),
});
