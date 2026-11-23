# ag1-252-peer

## Goal
Issue #252: AM-Q6 follow-ups (pid-reuse residual, the container refusal's own text, lineage guards tested, nits).

## Status
- Done: pid-reuse residual in transport.ts module doc and the plan's AM-Q6 residuals (spec §7.3 has no AM-Q6 paragraph yet, #240).
- Done: pid 0 peer (another PID namespace) gets cause `otherNamespace` and its own fix text.
- Done: tests for the namespace fallback before `walkTooDeep` and the `again.start` re-read guard.
- Done: records whose process died refuse nothing (starts read lazily, only before an unverified verdict).
- Done: cli-lineage.ts long comment wrapped; Windows Toolhelp comment left to stream W1.
- Skipped: `auth.ticket` `auth.denied` audit row `session`/`cause` lives in src/handlers.ts, which this branch was told to stay off.

## Next step
Coordinator runs the tests: agent-cli-lineage, chain, transport (apps/finisherd/test); then merge.

## Blockers/questions
- The audit-row nit needs a handlers.ts edit (one line: spread `refused.details` session/cause into `details`).

## Last verification
- tsc -p apps/finisherd/tsconfig.json: clean. Gates: see commit. Vitest not run here (coordinator).
