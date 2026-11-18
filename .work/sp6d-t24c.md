# sp6d-t24c

## Goal
Owner, 2026-11-17: key `media.templateCheck` and `media.svgCheck` verdicts (store, dedupe,
commit-gate lookup) on a BLAKE3 of the whole staged file, not the sampled probe fingerprint.

## Status
- Done: 6D Decision 29 implemented and documented (plan, sub-project 6 spec); kinds v2.
- Done: review of 13c4f520 S2, O1 (the SVG index moves only on a pass), O3 (Decision 29 v1 wording).
- Not done: O2 (hash while staging); the probe's answer would need a new field, kept as a re-read.
- Not here: S1 (template-at-look binding) goes on the Batch F branch (lotties.rs is another agent's).

## Next step
- Coordinator: review, then merge with Batch F.

## Blockers/questions
- fin-workers captions tests need FIN_FONT_CACHE (no warmed cache on the build host): run
  with FIN_REQUIRE_FONTS=1 where one exists.

## Last verification
- 2026-11-18: vitest 12 related files 227/227; finisherd typecheck; gates 37/37; fin-node clippy
  -D warnings (also test-hooks) and cargo test pass. fin-workers unchanged since 13c4f520.
