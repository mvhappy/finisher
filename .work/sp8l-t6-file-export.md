# sp8l-t6-file-export (#939, 8L Task 6)

## Goal
Export outputs placed in the exports folder (Decision 6): `plugins/files/export.ts`, the export half of `plugins/files/run.ts`, fin-node `plugin_files/out.rs` (+ napi `pluginFileOutputs`, `pluginFileMatches`), tests `plugin-file-export.test.ts`, `tests/file_out.rs`; stacked on sp8l-t5-file-import.

## Status
- Round 1 review (6 blockers + 2 optional) fixed: pinned-boundary confined moves, staged two-step placement with identity evidence in `placed.json` v2, state-file names refused, every move in `exports.json` after the sweep, 5C link refusals read as `FILE_OUTPUT_INVALID` (`jobs/planted.ts`).
- Not wired: Task 7 passes `serverData`, `projects.dirOf` and `swept` (the export sweep) to `makeFileRun` and serves `runExport` through `plugin.file.run`.

## Next step
Re-review of #939; then Task 7.

## Blockers/questions
- None.

## Last verification
- cargo test fin-node file_out (10) + file_stage (12); clippy fin-node + fin-errors -D warnings; fmt: pass.
- fin-node build:test; finisherd tsc; vitest plugin-file-*, plugins-command*, media-render-*, media-export-check, jobs-*, exports-pin: 20 files, 277 tests pass; gates.mjs: all 63 pass.
