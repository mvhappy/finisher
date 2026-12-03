# sp8i-t11b-forbid

## Goal
8I Tasks 11b and 11c, plus the Codex review's fixes (B1–B4, S5–S7).

## Status
- 11b, 11c and all seven review findings: committed and pushed; awaiting the Linux run.

## Next step
- Linux: cargo test -p fin-errors and regenerate errors.json/errors.ts from the export (`check-generated-types`); run the native tests below; fix what fails in `fix(…)` commits.

## Blockers/questions
- none

## Last verification
- pure vitest (archive config): 185 pass, 1 native-only failure (pre-existing, local_pack_styles_served_by_content_get).
- plugins-project-hooks + plugins-forbid-analyzers: 21/21 with a fin-node stub (archive/vitest.t11b.config.ts).
- contracts audit.test 15/15; tsc finisherd; biome; file-size, commit-messages, test-waits, private-door, principal-kind: pass.
- Linux only (native): analysis-stage (forbidden_analyzer_has_no_library_stage), plugins-content (forbidden_font_catalogs_leave_the_catalog_rpc), plugins-crash-loop-project (warm_process_stopped_for_project), plugins-project-hooks, plugins-project-offer, media-templates, console-plugin, plugins-hooks*; pnpm gates.
