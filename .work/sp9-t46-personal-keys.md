# sp9-t46-personal-keys

## Goal
Sub-project 9, Task 46 (#1169): a person's own device writes the keys the kernel key table marks personal (`ui.arrangements`, `ui.locale`) at the `user` layer without `settings.admin`; nobody else gains anything.

## Status
- Built; fix rounds 1 and 2 done; `sp4c-edit-breadth` merged in without conflict; the security seat re-reads fix round 2.
- Open, when the gates branch lands: the i18n error ledger needs a line for `CUSTOMISE_VALUE_TOO_LARGE`.
- Open, when the page-contracts branch lands: the page entry exports `inlineValueBytes` (`inline-value.ts`) and `isPersonsOwnDevice` (`principal-is.ts`); the page's `mayCall` asks the predicate and its rule for `customise.set` carries `personal`.
- Open, #1247: `customise.get` answers a layer file that does not read, with its path, to a caller without `settings.admin` (not this branch's change).
- Open, for the security seat to rule: on a disk with no room the stored value sent again is answered success while another value fails (`patchSection` asks that the folder takes a file, not that the disk has room).

## Next step
- Address what the re-read of fix round 2 finds, then land the branch.

## Blockers/questions
- None.

## Last verification
- After the merge, all green: `cargo test -p fin-errors -p fin-plugin-api` (565), `cargo test -p fin-core --test all analysis_language` (5), `cargo clippy -p fin-plugin-api -p fin-errors --all-targets -- -D warnings`.
- vitest, 59 files and 922 tests: finisherd's customise, chain, settings, ui-appearance and ui-keymap files, all of `packages/contracts/src`, `packages/core-types/src/generated.test.ts`.
- `pnpm regen` with no drift, `node scripts/check-typecheck.mjs`, `node scripts/gates.mjs --fast` (36 gates).
