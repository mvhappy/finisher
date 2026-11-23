# ag1-289-cap

## Goal
#289 step 1 of 4: path rules match past the 16-target cap (F1), probes in flight capped (F2 interim), nits.

## Status
- F1, F2 interim and the nits are implemented, with tests; tests not yet run (written test-first, run elsewhere).

## Next step
- Run: `npx vitest run apps/finisherd/test/agent-path-rules-cap.test.ts apps/finisherd/test/agent-path-probe.test.ts apps/finisherd/test/agent-file-tool-classes.test.ts apps/finisherd/test/agent-lift-cost.test.ts apps/finisherd/test/agent-path-rules.test.ts`, then the agent suite.
- Deferred to the path-worker step: F3 (a per-mount stuck set) and the final F2.

## Blockers/questions
- An oversized input's path rules are still renamed to bare tool rules by `permissions.ts` `naming`, so F1's matching there only shows in `pathRuleHit` (out of scope here).
- A 1024-target patch on a real disk runs ~2k probes two at a time inside one 100 ms wait: under load it fails closed.

## Last verification
- `npx tsc -p apps/finisherd/tsconfig.json`, `node scripts/check-file-size.mjs`, `node scripts/check-agent-spawn.mjs`: pass.
