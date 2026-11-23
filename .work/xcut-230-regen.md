# xcut-230-regen

Goal: Task 1 of docs/superpowers/plans/2026-11-23-arch-registries.md (#230): `pnpm regen` runs every generator in the staged order, also inside a conflicted merge (`--merge`, opt-in `--lock`).

Status: second review fixes in (lock seeded from integration + no-downgrade check, REGEN_NOT_REGENERATED, REGEN_USE_MERGE, restore on failure/signal, row-level lock check, stage sort, REGEN_MARKERS_STAGED); re-check pending. Do not merge from here.

Next step: re-check of the second review fixes; then coordinator merges with `xcut-230-generator` (stacked; may touch the stage-1/3 wiring). Task 2 implements `gen-registries.mjs --list --stage <s>` (prints `[{path, empty}]`).

Blockers/questions:
- Coordinator: accept stage 4 rerunning stages 1-3 (not only 1 and 3), needed to catch an exporter reading a mirror.
- Coordinator: error-catalogue row runs `packages/core-types/scripts/generate-errors.mjs` (the errors plan's exporter), not the bare cargo example.
- Coordinator: REGEN_LOCK_CHANGED also applies without `--merge` (a plain `pnpm regen` whose cargo would rewrite a stale Cargo.lock fails and puts it back).

Last verification (2026-11-23): regen.test.mjs 36/36 (the 12 new tests fail on the previous regen.mjs, except the integration-into-feature-direction guard); `node scripts/regen.mjs` on a clean tree exit 0, status clean; gates.mjs 50/50. Replay (scratch worktree, branch regen): 351797dc, 6059efa5, 0a6fed16 `--merge` exit 0, `git diff <merge> -- packages/core-types packages/contracts/registry.json` empty; 60b17575 `--merge --lock` (FIN_GATE_BASE=its first parent) exit 0, Cargo.lock identical to the real merge (568 packages, no version differences).
