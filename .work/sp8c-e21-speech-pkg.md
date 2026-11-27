# sp8c-e21-speech-pkg — 8C Task 21 (#684, task #799)

## Goal
Bundled `@finisher/speech` package (interim: raw CTC, no language), executables in the bundled
hashes (Decision 18), the test-language hook and its gate, `analysis.run`/`model.fetch` events.

## Status
- Done, reviewed (one Opus reviewer; findings fixed or rejected, see below), Task 21 ticked.
- Built against `home/sp8c-d17b-run` (task #814), merged in at its tip of 2026-11-27.
- Judge rulings and deviations: the plan's Task 21 As-built note.

## Next step
- Wait for `sp8c-d17b-run` on `sp4c-edit-breadth` (`git log --first-parent home/sp4c-edit-breadth
  --grep sp8c-d17b-run`); re-merge it if P3b pushes again, then land on a fresh integration copy.
- Merge commit body ends `Task: #799` then `Co-Authored-By`; after push: comment SHA on #684,
  `tasks done 799 --commit <sha> --branch sp4c-edit-breadth`; `wt-done` + target dir + ORT.

## Blockers/questions
- Owed by 17-run (#814): `run.ts` calls `analysis/journal.ts` `recordCacheHit` on a cache hit.
- Owed to the contracts lane: `plugin.list` `bundled.executables` (in-process only now).
- Owed to Task 22: CI runs `bundle-native-plugins.mjs` + `check-bundled-native.mjs` on releases.
- Owner: bundled code plugins install disabled (8A rule), so speech is off until enabled.
- Review #7 rejected: `@finisher` is a reserved publisher outside bundled (validate/kind.rs).

## Last verification (2026-11-27, after re-merging sp8c-d17b-run)
- cargo test fin-node (bundled, bundled_native, models), fin-core (events*, events_analysis),
  fin-registry plan, fin-analyze manifest: pass; clippy -D warnings, fmt: pass.
- vitest 11 files / 133 tests pass; node --test 41 pass; regen no diff; gates 57/57;
  e2e plugin-code ok. Mutation: tampered_executable_refused FAILS with the rule broken.
