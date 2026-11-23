# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: third review fixes in (integration merged: error-catalogue row runs; lost-upgrade lock rule, REGEN_TREE_DIRTY, REGEN_NO_MERGE, code checked before --list, NOT_REGENERATED over both passes, SIGHUP, Windows signal skip); re-check pending. Do not merge from here.

Next step: re-check of the third review fixes; then coordinator merges with `xcut-230-generator` (stacked; may touch the stage-1/3 wiring). Task 2 implements `gen-registries.mjs --list --stage <s>` (prints `[{path, empty}]`).

Blockers/questions:
- Coordinator: accept stage 4 rerunning stages 1-3 (not only 1 and 3), needed to catch an exporter reading a mirror.
- Coordinator: error-catalogue row runs `generate-errors.mjs` (errors.json, errors.ts only); the class ledger is its own row, `cargo run --locked -p fin-errors --example export_catalogue -- --ledger` (the landed exporter does not write classes.txt).
- Coordinator: `.gitattributes` has no `merge=union` for the two ledgers yet (plan Task 1 lists them; outside this fix's files).
- Coordinator: REGEN_LOCK_CHANGED also applies without `--merge` (a plain `pnpm regen` whose cargo would rewrite a stale Cargo.lock fails and puts it back).

Last verification (2026-11-24): regen.test.mjs 45/45 (the 9 new tests failed on the previous code); `node scripts/regen.mjs` on a clean tree (error-catalogue and class-ledger rows active, builds fin-errors) exit 0, status clean; gates.mjs 53/53.
