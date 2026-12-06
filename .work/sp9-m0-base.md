# sp9-m0-base

## Goal

Sub-project 9, milestone 0 base (Tasks 1–5: tokens, client test practice, i18n, the language and layout
gates, the page contract types), merged with integration and cleaned up before it lands.

## Status

Reviewed; waiting to land.

## Next step

- The lead pushes and lands the branch.

## Open items

- #1246: a number no check holds finite is typed `number` in the page types; the server contract closes it.
- The first Tailwind build (Task 10) checks what `bg-clip-video`, `bg-clip-audio` and `bg-clip-caption`
  compile to (a background colour, or `background-clip`); `tailwindcss` is not installed here yet.
- A lane that adds a code to `packages/contracts/errors.json` adds its line to the i18n error ledger in the
  same commit (`node scripts/check-i18n.mjs --write-ledger`).

## Blockers/questions

- None.

## Last verification

- After the merge of integration with Task 46 (`9603a29a1`) and its runner fix: the ledger line for
  `CUSTOMISE_VALUE_TOO_LARGE` written, the page entry exports `inlineValueBytes` and `isPersonsOwnDevice`
  (two rows, each red against a copy); page-contract, i18n and error-ledger script tests 175 passed;
  `pnpm test:client` 159 passed; `packages/contracts` vitest 330 passed, 1 skipped; type check exit 0;
  `pnpm regen` then the drift gate exit 0; `check-client-imports` exit 0; `node scripts/gates.mjs --fast`
  all 39 passed.
- After `fix(gates)` for the gate-runner row: `pnpm test:gates` 1991 tests, 0 failed.
