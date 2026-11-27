# l4-land-check

Goal: scripts/land-check.sh for the merge queue: gates, golden-schema check, affected cargo/wasm/vitest tests (land-plan.mjs), < 10 min warm on the queue machine.

## Status
- Review findings 1-14 fixed (fixpoint selection, land-refs.mjs scanner, preview → wasm, gate env, per-checkout target dir, clippy + CI step map, ndjson goldens, renames, tree-clean check, target-dir pruning).
- Time cut: default members built once (land-rust-tests.mjs build), selected binaries run beside vitest; release incremental measured (no gain), off.

## Next step
- Re-measure docs, TS-only, fin-wasm-only and fin-core ranges (cold and warm) on fresh heads; incremental on vs off for fin-core.
- After the review: land as before, `land-runner --once`, enable the service (left disabled for the maintenance).

## Blockers/questions
- #849 (plugin host / command registry tests) still red on integration; LAND_TIMEOUT is the owner's call.

## Last verification
- node --test scripts/land-*.test.mjs scripts/check-golden-schema.test.mjs: 37 pass; shellcheck clean.
