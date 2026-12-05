# @finisher/i18n

Every word a person reads comes from this package: the client, the desktop app's menus and dialogs,
error codes with their fixes, and plugin catalogues. English is the only language shipped; a new
language is one file. The design is §11.1 and row X3 of
`docs/specs/2026-12-05-sub-project-9-frontend-design.md`.

## Catalogues

- `messages/en/<area>.json` is the source language, one file per area of the product. An entry is
  `"key": { "message": "<ICU>", "description": "<for translators>" }`. Keys are semantic and
  unique across the areas; the description is required.
- `messages/<locale>.json` is a translation (`pt-BR.json`): the same entries, descriptions optional.
  Adding the file adds the language. Nothing lists the languages: the bundler reads the directory,
  and each translation is a chunk of its own, loaded when its language is first shown.
- After a change to `messages/en/`, run `pnpm regen`: it writes `src/generated/keys.ts`, the key
  union and each key's arguments, and fails on a key in two areas, a missing description and a
  message that is not ICU. `scripts/check-generated-types.mjs` holds the file.

## Use

```ts
import { formatters, i18n } from "@finisher/i18n";

i18n.t("selection.count", { count: 3 }); // "3 items selected"; the key and its arguments are typed
await i18n.setLocale(navigator.languages); // first with a catalogue, else English; loads on demand
i18n.subscribe(listener); // with getSnapshot(): the pair useSyncExternalStore takes
const { locale, direction } = i18n.getSnapshot();
formatters(locale).fileSize(1500); // "1.5 kB"; also number, date, duration, relativeTime, list, compare
formatters(locale).timecode(frames, fps); // the same in every locale
```

A message is looked for in the shown locale, its parents, then English (`pt-BR`, `pt`, `en`). A
plugin's catalogue is added with `addPluginCatalogue(namespace, { sourceLocale, locales })` and read
with `tPlugin`: the chain ends at the plugin's source language, and a key found nowhere renders
empty, never as the key.

## Pseudo-locales

`en-XA` (accented, 40 % longer, in brackets) and `ar-XB` (forced right to left) are made from
English while running and are never stored. `setLocale("en-XA")` shows one;
`availableLocales({ pseudo: true })` lists them for a developer's picker.

## Tests

`pnpm test:client packages/i18n`. The fixture tree `test/fixtures/messages/` is a catalogue
directory with translations, read the way the shipped one is (`test/support/i18n.ts`).
