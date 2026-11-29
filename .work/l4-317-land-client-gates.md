# l4-317-land-client-gates

## Goal
The land queue runs the client gates (client-path + skew in 3 shells, check-client-gates --report), strict, in the parallel tests group, with a pinned skew cache (#317).

## Status
- Rework (parallel group, own target dir, skew cache) and review fixes are in; land tests pass (140).
- Worker2 run 1b (cold cache): red only on check-skew-features (fixed); client gates 70m14s, the critical path.
- Integration merged (0939991f8); gates.mjs 60/60 and test:gates green there on worker2.
- Run 3b was killed by the measurement watchdog; land-check printed "passed" (signal bug): fixed, with tests.

## Next step
- Worker2 warm runs (load < 8 first): run 3c spec-only, run 4 Rust-changing; both need a cache hit and a passed client-gates row.
- Report the three runs side by side to l4, drop this file, `land submit --lane l4 --remote home`, tell l4 the entry.

## Blockers/questions
- Lane D's fu-317-frame-gates (skew-edits key 15) must land first.

## Last verification
- `node --test scripts/land-*.test.mjs scripts/build-skew-client.test.mjs`: 142 pass; shellcheck land-check.sh clean.
