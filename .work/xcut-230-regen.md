# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: fourth review fixes in (per-line lock downgrade rule; `check` mode confirms an unwritten output equal to its bootstrap; REGEN_NOT_A_MERGE for rebase/cherry-pick/revert; interrupt checked before staging and before success, with the index restored); re-check pending. Do not merge from here.

Next step: re-check of the fourth review fixes; then coordinator merges with `xcut-230-generator` (stacked; may touch the stage-1/3 wiring). Task 2 implements `gen-registries.mjs --list --stage <s>` (prints `[{path, empty}]`) and `--stage <s>` without `--write` as a check mode (exit 0 only without drift; regen's rows declare it as `check`).

Blockers/questions:
- Coordinator: accept stage 4 rerunning stages 1-3 (not only 1 and 3), needed to catch an exporter reading a mirror.
- Coordinator: error-catalogue row runs `generate-errors.mjs` (errors.json, errors.ts only); the class ledger is its own row, `cargo run --locked -p fin-errors --example export_catalogue -- --ledger` (the landed exporter does not write classes.txt).
- Coordinator: `.gitattributes` has no `merge=union` for the two ledgers yet (plan Task 1 lists them; outside this fix's files).
- Coordinator: REGEN_LOCK_CHANGED also applies without `--merge` (a plain `pnpm regen` whose cargo would rewrite a stale Cargo.lock fails and puts it back).

Last verification (2026-11-24): regen.test.mjs 54/54 (new lock, check-mode, rebase/cherry-pick tests failed on the previous code; the drift-negative and last-row-signal tests already passed); gates.mjs 53/53; `--merge` replay of 351797dc (sources from the real merge) leaves index and tree equal to it.
