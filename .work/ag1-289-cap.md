# ag1-289-cap

## Goal
#289 step 1 of 4: path rules match past the 16-target cap (F1), probes in flight capped (F2 interim), nits.

## Status
- F1, F2 interim and the nits done; the Codex review's 3 blockers and 2 optional findings fixed; tests not yet run after the fixes.

## Next step
- Run: `npx vitest run apps/finisherd/test/agent-path-rules-cap.test.ts apps/finisherd/test/agent-path-probe.test.ts apps/finisherd/test/agent-path-rules.test.ts apps/finisherd/test/agent-file-tool-classes.test.ts apps/finisherd/test/agent-lift-cost.test.ts apps/finisherd/test/agent-permissions.test.ts apps/finisherd/test/agent-codex-permissions.test.ts`, then the agent suite.
- Deferred to the path-worker step (#288): F3 (a per-mount stuck set), the final F2, the probe queue's FIFO head-of-line blocking.

## Blockers/questions
- A 1024-target patch on a real disk runs ~2k probes two at a time inside one 100 ms wait: under load it fails closed.
- A rule folder slower than 100 ms now holds for every request of its family (fail closed), until it answers.

## Last verification
- `npx tsc -p apps/finisherd/tsconfig.json`, `node scripts/check-file-size.mjs`, `node scripts/check-agent-spawn.mjs`: pass.
