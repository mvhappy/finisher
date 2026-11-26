# sp8c-d15-cold — 8C Task 15: the cold plugin kind and `analyze` v1 (Gitea #684)

## Goal
Plan Task 15 (`docs/superpowers/plans/2026-11-15-sub-project-8c-analysis-speech.md`): wiring extraction,
`coldPluginKind`, `plugin.analyze` v1, its params row, context handles and grants. Task ticked, As-built note written.

## Status
- Implemented, reviewed, all findings fixed or rejected (below); integration 2bfff7bf3 merged in (clean).

## Next step (worker1)
- On the merged tree: vitest plugins-cold, analysis-kind, packages/fin-node exports-pin, plugins-host-family,
  plugins-hooks, plugins-commands-server, jobs-materialiser, plugins-calls; tsc -p apps/finisherd;
  `pnpm regen` (expect no diff); `node scripts/gates.mjs`. Then land per brief, comment #684, cleanup.
- Needs a fresh fin-node test build (napi `analyzeResultCheck`, `plugin.analyze@1` row): vitest's global setup does it.

## Blockers/questions
- Owner: a Recipe holds no plugin id: two plugins with the same analyzer id+version and identical
  params/models/input make the same artifact id (Task 14's recipe).

## Review dispositions (Opus reviewer)
- B1 recipe not tied to the run: fixed (analyzer, version, params, models, input checked; tests).
- O2 dedupe per owner/project: documented (17-run serves the deduped submitter's project).
- O3 no Rust example analyzer: deviation recorded (SDK analyzer entry is Task 11's; Task 26 runs one).
- O4 realpath job dir: rejected, the engine resolves server data too (jobs/layer.ts realData).
- O5 unprepared cold spawn: fixed (refused INTERNAL, never unrooted). O6 manifest cache: fixed (mtime).
- O7 sync ORT hash: rejected (once per library identity per process). O8 undefined result: fixed.
- Minor: models must be exactly the analyzer's: fixed. Params schema check: 17-run's single site.

## Last verification
- Before merge: plugins-cold + analysis-kind + exports-pin 18/18; 15 touched suites 251 pass/1 skip;
  gates exit 0; tsc 0; regen (core-types doc line, committed); clippy -D warnings fin-node/fin-plugin-api
  clean except pre-existing examples/commit_overhead.rs (filed #795); cargo fmt clean.
- After merging 2bfff7bf3: cargo fin-node jobhost_params + fin-plugin-api analyze_protocol pass;
  the rest stopped (host saturated) — see Next step.
