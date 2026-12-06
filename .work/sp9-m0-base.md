# sp9-m0-base

## Goal

Sub-project 9, milestone 0 base (Tasks 1–5: tokens, client test practice, i18n, the language and layout
gates, the page contract types), merged with integration and cleaned up before it lands.

## Status

Cleanup in review.

## Next step

- The lead reviews the cleanup, then pushes and lands the branch.

## Open items

- `CUSTOMISE_VALUE_TOO_LARGE` needs its line in `scripts/i18n-error-ledger.json`, and the page entry
  exports the cap's measure (`inlineValueBytes`) and the own-device predicate, with a row each, once branch
  sp9-t46-personal-keys is in the tree.
- #1246: a number no check holds finite is typed `number` in the page types; the server contract closes it.
- The first Tailwind build (Task 10) checks what `bg-clip-video`, `bg-clip-audio` and `bg-clip-caption`
  compile to (a background colour, or `background-clip`); `tailwindcss` is not installed here yet.
- A lane that adds a code to `packages/contracts/errors.json` adds its line to the i18n error ledger in the
  same commit (`node scripts/check-i18n.mjs --write-ledger`).

## Blockers/questions

- None.

## Last verification

- After the fixes of the cleanup's review (`381ac216a`): `pnpm test:client` 20 files, 159 passed; the changed
  script tests (`node --test`, 7 files) 193 passed; `node scripts/check-typecheck.mjs` exit 0; `pnpm regen`
  no drift; `check-i18n`, `check-logical-css` and `check-test-waits` exit 0; `node scripts/gates.mjs --fast`
  all 39 passed.
