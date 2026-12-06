# @finisher/i18n

Every word a person reads comes from this package: the client, the desktop app's menus and dialogs,
error codes with their fixes, and plugin catalogues. English is the only language shipped; a new
language is one file. The design is §11.1 and row X3 of
`docs/specs/2026-12-05-sub-project-9-frontend-design.md`.

## Catalogues

- `messages/en/<area>.json` is the source language, one file per area of the product. An entry is
  `"key": { "message": "<ICU>", "description": "<for translators>" }`. Keys are semantic and
  unique across the areas; the description is required.
- `messages/<locale>.json` is a translation (`pt-BR.json`, `zh-Hant.json`): the same entries,
  descriptions optional. Adding the file adds the language. Nothing lists the languages: the
  bundler reads the directory, and each translation is a chunk of its own, loaded when its
  language is first shown.
- After a change to `messages/en/`, run `pnpm regen`. It writes `src/generated/keys.ts` (the key
  union and each key's arguments) and `src/generated/source.ts` (the messages the bundle loads,
  without the descriptions, which are for translators and never ship). It fails on a key in two
  areas, a missing message or description and a message that is not ICU.
  `scripts/check-generated-types.mjs` holds both files.

## Entries

- `@finisher/i18n` is the shipped catalogues: `shippedI18n(options)`, and the key types
  `Messages` and `MessageKey`. It needs a bundler (it globs `messages/`).
- `@finisher/i18n/core` is everything else and needs none, so plain Node imports it by name:
  `createI18n`, `formatters`, `fallbackChain`, `resolveLocale`, `directionOf`, the pseudo-locale
  names, `mergeAreas` and `argumentsOf`.

## Use

```ts
import { shippedI18n } from "@finisher/i18n";
import { formatters } from "@finisher/i18n/core";

const i18n = shippedI18n({ onProblem }); // once, where the app starts
// With "clips.count": { "message": "{count, plural, one {# clip} other {# clips}}", ... } in messages/en/:
i18n.t("clips.count", { count: 3 }); // "3 clips"; a key that is not declared, or other arguments, does not type-check
await i18n.setLocale(navigator.languages); // first with a catalogue, else English; loads on demand
i18n.subscribe(listener); // with getSnapshot(): the pair useSyncExternalStore takes
const { locale, direction } = i18n.getSnapshot();
formatters(locale).fileSize(1500); // "1.5 kB"; also number, date, duration, relativeTime, list, compare
formatters(locale).timecode(frames, fps); // the same in every locale
```

A message is looked for in the shown locale, the forms of it with its likely script, its shorter
tags, then English (`pt-BR`, `pt-Latn-BR`, `pt-Latn`, `pt`, `en`). The chain never crosses scripts:
a file named by a language alone is in that language's likely script, so `zh.json` is Simplified
and is read by `zh-CN` but not by `zh-TW`, whose chain is `zh-TW`, `zh-Hant-TW`, `zh-Hant`, `en`.

Known limit: catalogues are found by language, script and region subtags; CLDR's regional parents
are not followed, so `es-MX` does not read `es-419.json` and `en-AU` does not read `en-001.json`.

Plugin catalogues are set with
`setPluginCatalogues({ [namespace]: { sourceLocale, locales } })` (null takes one away) and read
with `tPlugin`: the chain ends at the plugin's source language.

## What a person sees when a message is wrong

Never a key. A key missing from the shown language, a message that is not ICU, or one that cannot
be formatted with the values given falls to the next language of the chain, for that key alone;
when no language can show it, the text is empty. A translation file with a bad entry is still
shown, and a file not named after a language is left out.

A fallback for a missing key is silent: it is how a partial translation works. A key a
translation lacks is reported nowhere while running and by no gate today (`check-i18n` reads a
translation for unknown keys, syntax and arguments, not for the keys it lacks); it is found as
source-language text when that language is shown. Every other problem is reported once through
`onProblem(namespace, key, locale, reason)` (`ProblemReason` lists the reasons): a key that no
language of the chain has (`missing`), a message that is not ICU, one that cannot be formatted, a
bad entry or file. The namespace is null for first-party messages.

## Pseudo-locales

`en-XA` (accented, 40 % longer, in brackets) and `ar-XB` (forced right to left) are made from
English while running and are never stored. `setLocale("en-XA")` shows one;
`availableLocales({ pseudo: true })` lists them for a developer's picker. Their numbers and dates
are English (`formatters`). A message keeps the plural rules of the catalogue it is made from:
English for a first-party message, a plugin's source language for the plugin's own.

## The gate

`scripts/check-i18n.mjs` (in `pnpm gates`, and in its fast set) holds the rules; its header lists
them. In the client, the desktop app and the design system it refuses a literal where a person
reads it and a message joined from pieces. It refuses a key that is used but not in `messages/en/`,
a key there that no product source names, and arguments that are not the message's. It reads every
file under `messages/`: a translation is named after a language, each message parses, has a key of
the source language and takes that message's arguments. An error code of
`packages/contracts/errors.json` has its words, `error.<CODE>.message` and `error.<CODE>.fix`, or
its line in `scripts/i18n-error-ledger.json`; a reason's words are `error.<CODE>.reason.<reason>`.

## Writing UI under the gates

`scripts/check-i18n.mjs` and `scripts/check-logical-css.mjs` read every commit. No comment silences
a finding; each code has its way out:

- `I18N_LITERAL`: text a person reads is a message: add the key and show it with `t("<key>")`. A
  number or a unit is an argument, formatted by `formatters(locale)`; a format or codec name comes
  from data; a command goes in `<code>`. What is not text says so by its place: one token in a
  component's prop that is not named for text (`variant="primary"`), `data-*`, a table of keys
  under a name that is not text (`labelKey`). A product's own name passes alone.
- `I18N_JOINED`: pass the value to the message as an argument; beside a node (`{icon}`), give
  the message an element of its own, `<span>{t("<key>")}</span>`. Any function called `t` or
  `tPlugin` is read as the message call, so `curve.t(x) + 1` is refused too: one that is not the
  message call takes another name.
- `I18N_KEY_MISSING`, `I18N_NO_DESCRIPTION`: add the entry, with its description, and `pnpm regen`.
- `I18N_ARGUMENTS`: give the message exactly the arguments it names.
- `I18N_KEY_UNUSED`: delete the key, or write it whole as a string in product source.
- `I18N_BAD_LOCALE`, `I18N_BAD_MESSAGE`, `I18N_UNKNOWN_KEY`, `I18N_BAD_CATALOGUE`: fix the file
  under `messages/` as the finding says.
- `I18N_ERROR_UNWORDED`: add the new code to `scripts/i18n-error-ledger.json` at the line named,
  or write its words. `I18N_ERROR_LEDGER`: the ledger names the codes without words, sorted, each
  once, and nothing else. Delete the line where the finding says so (a code that has its words
  now, or is no code of the error list); for a code out of order or a file that is not
  `{ "codes": [...] }`, `node scripts/check-i18n.mjs --write-ledger` writes the file again.
- `I18N_ERROR_KEY`: an error's keys are `error.<CODE>.message` and `error.<CODE>.fix`, both, and
  `error.<CODE>.reason.<reason>` for each reason the code gives. They are looked up by the code
  while running, so no source names them, and `<CODE>` is a code of `packages/contracts/errors.json`.
- `I18N_PARSE`: fix the syntax; the scanner's plugins are `parseSource` in `scripts/i18n/source.mjs`.
- `LOGICAL_CSS`: write the logical form the finding names (`ms-2`, `inset-inline-start`). Where a
  side is meant in both directions, say so: `ltr:left-0 rtl:left-0`, or a `[dir="rtl"]` or
  `:dir(rtl)` rule in a stylesheet. A string that only looks like a class takes another name.
  A position measured in pixels of the viewport or of a video frame does not mirror: write it at
  the call, `style={physicalStyle({ left: x, top: y })}` (`@finisher/ui`). Only `left`, `right`,
  `top`, `bottom`, `inset` and a transition of them pass there: a side of margin, padding or
  border (`marginLeft`, `margin: "0 1px 0 2px"`, `transition: "margin-left 1s"`) is layout and is
  refused there as anywhere, and so is a side written as a value (`textAlign: "left"`, a `float`).
  An object given to any other function in a style is read as a style, written at the call or
  named from a `const` in reach of it (the finding names the call): give a function that makes a
  style what was measured (`toStyle(rect)`), not an object that names sides.

## Tests

`pnpm test:client packages/i18n`; the generator's are `node --test scripts/i18n-generate.test.mjs`.
The fixture tree `test/fixtures/messages/` is a catalogue directory with translations, read the
way the shipped one is (`test/support/i18n.ts`).
