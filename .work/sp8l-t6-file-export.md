# sp8l-t6-file-export (#939, 8L Task 6)

## Goal
Export outputs placed in the exports folder (Decision 6): `plugins/files/export.ts`, the export half of `plugins/files/run.ts`, fin-node `plugin_files/out.rs` (+ napi `pluginFileOutputs`, `pluginFileMatches`, `pluginFileMove`, `pluginFileRemove`), tests `plugin-file-export.test.ts`, `tests/file_out.rs`; stacked on sp8l-t5-file-import.

## Status
- Round 2 fixed under the reviewer's threat model (export.ts module docs): every move walked from the project root handle (fin-shm confined commit), stage copied (out/ kept) under the sweep's name form, final move held to the recorded identity and size (`fin_shm::commit_output_identified`), identities from handles, `placed.json` v3 replay by identity (copy fallback by size+hash when attempted), stranded stage removed by identity (`fin_shm::remove_confined`).
- Not wired: Task 7 passes `serverData`, `projects.dirOf` and `swept` (the export sweep) to `makeFileRun` and serves `runExport` through `plugin.file.run`.
- Round 3 fixed under the refined goal (export.ts module docs): Windows confined walk opens and makes every folder below the root, the copy's temporary and the removed file relative to the parent's handle (`NtCreateFile`, `OBJ_DONT_REPARSE`); a copy whose temporary was swapped before its rename is refused `changed`; the start-up sweep never follows a link out of a recorded folder. Merged home/sp8l-t5-file-import (1a3117867).
- Round 4 fixed: the start-up sweep lists and removes relative to a folder handle reached by a no-follow walk from the file system's root (`fin_shm::remove_matching_confined`, napi `pluginFileSweep`); a destination inside the project is fixed at the run as project-relative names (`ExportTarget.parts`) and walked as is at the placement, never re-resolved.
- Round 5: the unix confined walk opens folders search-only (`O_PATH`/`O_SEARCH`), so a 0o111 ancestor is passed.
- Round 6: a person's destination is resolved once at the run (`canonicalOf`: owner links followed, a link lying in agent-writable space refused `linkedFolder`), stored as `parts` (inside) or `abs` (outside) and walked as is; `.finisher` refused on every name walked.
- Round 7-8: any link whose folder is in the workspace (as spelled or resolved) is the agent's, refused; `inside()` takes `..drop` as a name; link targets and stored names split on the platform's separators only; the Windows walk compares names case-insensitively (`CompareStringOrdinal`). Nested `.finisher` inside agent space documented as not a protected place.
- Round 9: on Windows any requested name, or link target name followed, of the 8.3 short-name form is refused `shortName` before classification (`isShortName`, `shortNameIn`).
- Merged home/sp8l-t5-file-import (8b168788e, the #877 egress rule): exports carry their call's egress decision (`FileExportRequest.decided`: drift re-check, spend at submit, `host.egress`); no commit.
- Windows code compiled and linted only, never run.

## Next step
Re-review of #939; then Task 7.

## Blockers/questions
- None.

## Last verification
- cargo test fin-errors, fin-shm, fin-node file_out (10) + file_stage (12); clippy fin-shm, fin-node, fin-errors -D warnings; Windows clippy fin-shm; fmt: pass.
- regen clean; fin-node build:test; finisherd tsc; vitest plugin-file*, plugins-command*, agent-rules-plugin-egress*, media-render-*, media-export-check, media-look*, test/jobs, jobs-*, exports*: 60 files, 782 pass, 2 skipped; gates.mjs: all 66 pass.
