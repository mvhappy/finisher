# l4-land-check

Goal: scripts/land-check.sh for the merge queue: gates, golden-schema check, affected cargo/wasm/vitest tests (land-plan.mjs), < 10 min warm.

## Status
- land-plan.mjs (+ tests), check-golden-schema.mjs (+ tests), land-check.sh, README "Landing" paragraph committed.
- Golden check verified on the real 11 → 12 bump (3510b7892 flags fonts.json; 3cbf7aeca passes) and every earlier bump merge.

## Next step
- Measure warm real times on worker2 (docs, TS, fin-wasm, fin-core ranges) in a scratch clone; cut time if fin-core > 10 min.

## Blockers/questions
- none

## Last verification
- node --test scripts/land-plan.test.mjs scripts/check-golden-schema.test.mjs: pass; shellcheck clean.
