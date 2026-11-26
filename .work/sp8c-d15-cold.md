# sp8c-d15-cold — 8C Task 15: the cold plugin kind and `analyze` v1 (Gitea #684)

## Goal
Plan Task 15 (`docs/superpowers/plans/2026-11-15-sub-project-8c-analysis-speech.md`): wiring extraction,
`coldPluginKind`, `plugin.analyze` v1, its params row, context handles and grants. As-built note written.

## Status
- Implemented, reviewed (1 blocker + 7 optional, dispositions in the report/As-built note), targets green.

## Next step
- Gates rerun (timed out under host load); then land: re-merge integration, merge --no-ff, push, comment #684.

## Blockers/questions
- Owner: a Recipe holds no plugin id (two plugins, same analyzer id+version → same artifact id).

## Last verification
- vitest plugins-cold, analysis-kind, exports-pin: 18/18; 15 touched suites: 251 pass / 1 skip.
- cargo test fin-node jobhost_params, fin-plugin-api analyze_protocol; clippy fin-node/fin-plugin-api clean
  (pre-existing examples/commit_overhead.rs error on integration); fmt; tsc; regen (core-types doc line).
