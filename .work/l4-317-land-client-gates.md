# l4-317-land-client-gates

## Goal
The land queue runs the client gates (client-path + skew in 3 shells, check-client-gates --report), strict, in the parallel tests group, with a pinned skew cache (#317).

## Status
- Rework (parallel group, own target dir, skew cache) and review fixes are in; land tests pass (140).
- Worker2 run 1b (cold cache): land-check red only on check-skew-features (fixed); client gates 70m14s, the critical path.

## Next step
- Worker2 warm runs: warm cache with no Rust change, then a warm cache with a Rust-changing base.
- Report the three runs side by side to l4, drop this file, `land submit --lane l4 --remote home`, tell l4 the entry.

## Blockers/questions
- Lane D's fu-317-frame-gates (skew-edits key 15) must land first.

## Last verification
- `node --test scripts/land-*.test.mjs scripts/build-skew-client.test.mjs`: 140 pass; `node scripts/check-skew-features.mjs`: clean.
