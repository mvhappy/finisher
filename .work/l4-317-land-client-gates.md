# l4-317-land-client-gates

## Goal
The land queue runs the client gates (client-path + skew in 3 shells, check-client-gates --report), strict, in the parallel tests group, with a pinned skew cache (#317).

## Status
- Rework (parallel group, own target dir, skew cache) and review fixes are in; land tests pass (140).
- Worker2 run 1b (cold cache): red only on check-skew-features (fixed); client gates 70m14s, the critical path.
- Integration merged (0939991f8); gates.mjs 60/60 and test:gates green there on worker2.
- The signal bug (a killed check printed "passed") landed separately as 110a480a8; integration merged (d339f9a34).

## Next step
- pc-worker runs A (cold prime), B (warm, spec-only), C (warm, Rust-changing), started once the queue has < 3 entries; B and C need a cache hit and a passed client-gates row.
- Report the three runs side by side to l4, drop this file, `land submit --lane l4 --remote home`, tell l4 the entry.

## Blockers/questions
- Lane D's fu-317-frame-gates (skew-edits key 15) must land first.

## Last verification
- `node --test scripts/land-*.test.mjs scripts/build-skew-client.test.mjs`: 145 pass; shellcheck land-check.sh clean.
