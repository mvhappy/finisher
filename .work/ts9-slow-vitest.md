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
- workspace-watch: finish the interleaved A/B and FIN_STRICT_TIMING=1 runs, gates, push.

## Blockers/questions
- none

## Last verification
- analysis-stage alone, twice, full config: 26/26 passed.
