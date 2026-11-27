# fu-6f-t22-budgets — 6F Task 22 (#805): latency and budget instrumentation

## Goal
Harness rows that measure and record (JSON test output) drops at the headless rAF, scrub latency,
quantum cost and the in-page A/V offset; §14 bounds gated only under FIN_STRICT_TIMING=1.

## Status
- Implemented; `harness budgets av-sync` 15/15 on Chromium and both Electron shells; As-built note written.
- Awaiting coordinator review; not merged into sp4c-edit-breadth.

## Next step
- Review findings, if any; the coordinator lands it.

## Blockers/questions
- Chromium's on-time A/V p95 was 29 ms against the 33.3 ms CI bound on a loaded host: little headroom.

## Last verification
- 2026-11-27: harness budgets av-sync 15/15 (3 shells, Chromium re-run after the last edit); vitest player.test.ts 13/13; tsc clean; gates 57/57.
