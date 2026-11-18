# sp6d-t24c

## Goal
Owner, 2026-11-17: key `media.templateCheck` and `media.svgCheck` verdicts (store, dedupe,
commit-gate lookup) on a BLAKE3 of the whole staged file, not the sampled probe fingerprint.

## Status
- Done: 6D Decision 29 implemented and documented (plan, sub-project 6 spec); kinds v2.

## Next step
- Coordinator: review, then merge with Batch F.

## Blockers/questions
- fin-workers captions tests need FIN_FONT_CACHE (no warmed cache on the build host): run
  with FIN_REQUIRE_FONTS=1 where one exists.

## Last verification
- 2026-11-18: vitest 12 related files 205/205; finisherd typecheck; gates 37/37; clippy -D
  warnings (fin-media, fin-node, fin-workers, also test-hooks); cargo test fin-media, fin-node,
  fin-workers (lavapipe, without FIN_REQUIRE_FONTS) all pass.
