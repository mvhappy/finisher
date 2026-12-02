# sp8l-t6-file-export (#939, 8L Task 6)

## Goal
Export outputs placed in the exports folder (Decision 6): `plugins/files/export.ts`, the export half of `plugins/files/run.ts`, fin-node `plugin_files/out.rs` (+ napi `pluginFileOutputs`), tests `plugin-file-export.test.ts`, `tests/file_out.rs`; stacked on sp8l-t5-file-import.

## Status
- Done: out/ checks (Rust, every FILE_OUTPUT_INVALID reason), `exportFolder` in `media/destination.ts`, `exportTarget`/`placeExport` (no-replace, `-<n>` suffix, rerun record `placed.json`), `runExport`, generated `FileExported` answer type.
- Not wired: `makeFileRun(...).directions.export` and `runExport` are served by `plugin.file.run` in Task 7 (wiring.ts must pass `serverData` and `projects.dirOf`).

## Next step
Review of #939; Task 7 wires `runExport` (`out` from the RPC) and the export handler.

## Blockers/questions
- None.

## Last verification
- cargo test fin-node file_out (9) + file_stage (12), fin-plugin-api tests, clippy fin-node + fin-plugin-api -D warnings, fmt: pass.
- finisherd tsc; vitest plugin-file-export/import/kind + plugins-command*: 9 files, 113 tests pass; gates.mjs: all 63 pass.
