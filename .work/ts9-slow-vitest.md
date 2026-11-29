# ts9-slow-vitest (TEST-SPEED Task 9, #867)

Goal: make the slowest vitest files faster without dropping a test or an assertion.

## Status
- analysis-stage: the two jobs held to be caught running no longer make the next run sleep
  (probe `release`): tests 47.7 s -> 12.2 s alone, 26/26.
- analysis-catalog, analysis-api, media-encoder-quality: under 1 s of tests each; the rest is
  vitest's global setup (build:test, fresh-bins), which is L4's and lane b's. No in-file win.
- speech-tasks: one test, 3.5 s of real work (finisherd + check on the cached fixture). No win.
- workspace-watch (#846 merged in): 26 tests sum 8.6 s; the 17 min run was global setup (addon
  release build 8.5 min under IO pressure). Seven settles that waited on a refresh's end now wait
  for `onRefresh` (unchanged_registered, racy_hash, failing_watcher_backs_off).

## Next step
- Land through the queue. Codex review owed when codex_o resets (2026-11-29); fix findings in-branch or follow-up.

## Blockers/questions
- none

## Last verification
- analysis-stage alone, twice, full config: 26/26 passed.
- worker2, a5d6a71f4: `node scripts/gates.mjs` rc 0 (59/59, 1738 s).
- worker2, workspace-watch FIN_STRICT_TIMING=1 interleaved, 6 runs each side at load 4-15:
  before 26/26 x6 (vitest 18.9-20.3 s), after 26/26 x6 (16.5-18.8 s); normal after 26/26 x2.
  No failure or stall either side. Changed tests: racy 1620->1165 ms, unchanged 420->115 ms,
  backoff 635->70 ms. The earlier pc-worker stall (load ~100) did not reproduce.
