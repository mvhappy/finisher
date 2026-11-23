# ag1-371-builtin-rules

## Goal
Issue #371: the built-in harness's workspace tools (`workspace_read|write|list`) are decided by the provider permissions (path rules) before they run: deny is a tool error, ask a `provider` card the call waits on, allow runs.

## Status
- Done: `builtin/workspace-rules.ts` (`ruledWorkspaceTools`, `builtinExecutor` used by `wiring.ts`), `builtin/workspace-names.ts` (workspace-relative card names), spec §7.4.
- Review fixes done: wait cap no longer denies (the call watches its card), withdrawn cards on abort or a failed wait, retryable errors when no card opens, no host path on cards, remember writes the decided name.

## Next step
- Re-review, then merge into the integration branch; close #371 citing the merge commit.
- Follow-up issue (coordinator): `fin` calls and the frame reader reach workspace files outside the path rules (review point 5).

## Blockers/questions
- None. `provider-requests.ts` untouched (only `denyMessage` imported; its default branch has no "Do not retry").

## Last verification
- vitest (scratch config, cli-homes globalSetup only): agent-builtin-rules, agent-permissions, agent-path-rules, agent-remember-lift: 81 passed.
- Red check: with the wait-cap and relative-name fixes reverted, 4 of the new tests fail.
- tsc -p apps/finisherd: clean. check-file-size, check-cloud-imports, check-module-escapes, check-strip-types, check-error-ledger: pass.
