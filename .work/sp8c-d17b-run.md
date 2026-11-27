# sp8c-d17b-run — 8C Task 17, run half

## Goal
`analysis.run`, `analysis.runLibrary`, recipes, analyzer choice, params and the making half of
`analysis.status` (plan 8C Task 17-run), test-first; record and admit every run's input.

## Status
- Implemented and wired; plan's 17-run box ticked with its As-built note and deviations.
- Review fixes B1, B2, O1–O4 and re-check 1–4 done (As-built note updated).
- Owner decisions taken in (2026-11-27): `RecipeInput.language`; qualified `spec.analyzer`;
  admit every run's input; build `runLibrary` here (`libraryOnlyRights` for Task 18).

## Next step
Owner review and landing (not merged by this lane).

## Blockers/questions
- No content-language setting exists (arch §17.1): `contentLanguageOf` seam answers none.

## Last verification
- 2026-11-27 (after re-check fixes): finisherd tsc ok; vitest 44 files 399 passed; gates 57/57.
  No Rust changed since cargo test and clippy passed at 78b352974.
