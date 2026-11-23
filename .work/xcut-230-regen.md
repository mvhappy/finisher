# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: Codex review fixes in (skipped rows out of the generated set, lock re-check and restore, REGEN_SYMLINK, index bootstrap and ledgers, `/` paths, `import.meta.main`); re-check pending. Do not merge from here.

Next step: Codex re-check of the review fixes; then coordinator merges with `xcut-230-generator` (stacked; may touch the stage-1/3 wiring). Task 2 implements `gen-registries.mjs --list --stage <s>` (prints `[{path, empty}]`).

Blockers/questions:
- Coordinator: accept stage 4 rerunning stages 1-3 (not only 1 and 3), needed to catch an exporter reading a mirror.
- Coordinator: error-catalogue row runs `packages/core-types/scripts/generate-errors.mjs` (the errors plan's exporter), not the bare cargo example.
- Coordinator: REGEN_LOCK_CHANGED also applies without `--merge` (a plain `pnpm regen` whose cargo would rewrite a stale Cargo.lock fails and puts it back).

Last verification (2026-11-23): regen.test.mjs 24/24 (the 10 new tests fail on the previous regen.mjs); `pnpm regen` on a clean tree exit 0, no generated diff; gates.mjs 50/50.
