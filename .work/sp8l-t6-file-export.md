# sp8l-t6-file-export (#939, 8L Task 6)

## Goal
Export outputs placed in the exports folder (Decision 6): `plugins/files/export.ts`, the export half of `plugins/files/run.ts`, fin-node `plugin_files/out.rs` (+ napi `pluginFileOutputs`, `pluginFileMatches`, `pluginFileMove`, `pluginFileRemove`), tests `plugin-file-export.test.ts`, `tests/file_out.rs`; stacked on sp8l-t5-file-import.

## Status
- Round 2 review fixed under the reviewer's threat model (export.ts module docs): every move walked from the project root handle (fin-shm confined commit), stage copied (out/ kept) under the sweep's name form, final move held to the recorded identity and size (`fin_shm::commit_output_identified`), identities from handles, `placed.json` v3 replay by identity (copy fallback by size+hash when attempted), stranded stage removed by identity (`fin_shm::remove_confined`).
- Not wired: Task 7 passes `serverData`, `projects.dirOf` and `swept` (the export sweep) to `makeFileRun` and serves `runExport` through `plugin.file.run`.
- Pending: merge of the sp8l-t4-file-kind fix (fin-errors keys) after #938's round — the controller asks; do not merge t4/t5 unasked.

## Next step
Re-review of #939; then Task 7.

## Blockers/questions
- None.

## Last verification
- cargo test fin-shm (all) and fin-node file_out (10) + file_stage (12); clippy fin-shm, fin-node, fin-errors -D warnings; Windows clippy fin-shm (all targets); fmt: pass.
- fin-node build:test; finisherd tsc; vitest plugin-file-*, plugins-command*, media-render-*, media-export-check, jobs-*, exports-pin, exports: 21 files, 282 tests pass; gates.mjs: all 63 pass.
