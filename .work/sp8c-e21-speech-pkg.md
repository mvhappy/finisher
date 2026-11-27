# sp8c-e21-speech-pkg — 8C Task 21 (#684, task #799)

## Goal
Bundled `@finisher/speech` package (interim: raw CTC, no language), executables in the bundled
hashes (Decision 18), the test-language hook and its gate, `analysis.run`/`model.fetch` events.

## Status
- Done, reviewed (one Opus reviewer; findings fixed or rejected, see below), Task 21 ticked.
- #814 (17-run) is on integration (76f169e41); integration merged into this branch.
- Owner, 2026-11-27: speech stays off by default until Task 25's gate (in the As-built note).
- In progress: `run.ts` cache-hit branches call `recordCacheHit` (test row committed and
  failing by design; the change: `journal?` in RunDeps/RunSources, `journal:
  diagnostics.journal` in handler-ctx.ts, `hit()` before both `cached: true` returns).
- Judge rulings and deviations: the plan's Task 21 As-built note.

## Next step
- Apply the run.ts change; rerun analysis/plugins vitest, tsc, fin-node bundled*, regen,
  gates, e2e plugin-code; then land on a fresh integration copy.
- Merge commit body ends `Task: #799` then `Co-Authored-By`; after push: comment SHA on #684,
  `tasks done 799 --commit <sha> --branch sp4c-edit-breadth`; `wt-done` + target dir + ORT.

## Blockers/questions
- Review #7 rejected: `@finisher` is a reserved publisher outside bundled (validate/kind.rs).

## Last verification (2026-11-27, after re-merging sp8c-d17b-run)
- cargo test fin-node (bundled, bundled_native, models), fin-core (events*, events_analysis),
  fin-registry plan, fin-analyze manifest: pass; clippy -D warnings, fmt: pass.
- vitest 11 files / 133 tests pass; node --test 41 pass; regen no diff; gates 57/57;
  e2e plugin-code ok. Mutation: tampered_executable_refused FAILS with the rule broken.
