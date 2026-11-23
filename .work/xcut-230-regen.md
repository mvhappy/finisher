# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: Codex review fixes in (skipped rows out of the generated set, lock re-check and restore, REGEN_SYMLINK, index bootstrap and ledgers, `/` paths, `import.meta.main`); re-check pending. Do not merge from here.

Next step: Codex re-check of the review fixes (with Task 2), then land Task 1.

Blockers/questions: none (coordinator accepted stage 4 rerunning 1-3, the generate-errors.mjs row, and REGEN_LOCK_CHANGED without --lock).

Last verification (2026-11-23): regen.test.mjs 24/24 (the 10 new tests fail on the previous regen.mjs); `pnpm regen` on a clean tree exit 0, no generated diff; gates.mjs 50/50.
