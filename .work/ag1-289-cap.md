# ag1-289-cap

## Goal
#289 step 1 of 4: path rules match past the 16-target cap (F1), probes in flight capped (F2 interim), nits.

## Status
- F1, F2 interim, the nits and both Codex re-checks' findings done (monotonic injectable probe clock, Grep/Glob keep the oversized text fallback).

## Next step
- Run: `npx vitest run apps/finisherd/test/agent-path-rules-cap.test.ts apps/finisherd/test/agent-path-probe.test.ts apps/finisherd/test/agent-path-rules.test.ts apps/finisherd/test/agent-file-tool-classes.test.ts apps/finisherd/test/agent-lift-cost.test.ts apps/finisherd/test/agent-permissions.test.ts apps/finisherd/test/agent-codex-permissions.test.ts`, then the agent suite.
- Deferred to the path-worker step (#288): F3 (a per-mount stuck set), the final F2, the probe queue's FIFO head-of-line blocking.

## Blockers/questions
- Interim limit (documented, path-rules.ts "The cap"): several hundred distinct paths can miss the probes' one 100 ms wait under load and fail closed; #288 replaces the probes.
- A rule folder slower than 100 ms now holds for every request of its family (fail closed), until it answers.

## Last verification
- tsc, check-file-size, check-agent-spawn pass; vitest (globalSetup cli-homes only), 9 files (path-rules-cap, path-probe, path-rules, file-tool-classes, lift-cost, permissions, codex-, claude-permissions, cli-home): 131 passed, 14 skipped, 3 runs.
