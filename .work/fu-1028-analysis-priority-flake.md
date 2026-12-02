# fu-1028-analysis-priority-flake

Goal: #1028 — analysis-stage tests hold the caught analysis on a test-released gate, not a timed sleep.

Status: 90a74a6e6 reviewed NOT LAND (B+) on the probe's `held()` deadline; fixed since, unverified.
- Fixed: probe `held()` watches the probe dir for the release file (fs.watch) and races the caller's
  `sleepMs` run time; no `Date.now() + ms` deadline or 50 ms poll. Checked standalone only (4 cases ok);
  `node scripts/check-test-waits.mjs` passes.
- Merged current home/sp4c-edit-breadth (clean, no generated conflicts); not built or tested since
  (worker2 builds stopped by owner order).

Next step: on another machine: fin-node build:test; archive repro (old fails, new passes; see #1028
comment); analysis-stage file 3x FIN_STRICT_TIMING=1; finisherd typecheck; `pnpm gates`; push; lane C lands.

Blockers/questions: none.

Last verification (before the probe fix and merge): repro old 0/3 pass, new 3/3; strict file 10/10 (30/30); typecheck ok; gates 63/63.
