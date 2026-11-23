# ag1-371-builtin-rules

## Goal
Issue #371: the built-in harness's workspace tools (`workspace_read|write|list`) are decided by the provider permissions (path rules) before they run: deny is a tool error, ask a `provider` card the call waits on, allow runs.

## Status
- Done: `builtin/workspace-rules.ts` (`ruledWorkspaceTools`), wired in `wiring.ts` under `waitingOnApprovals`; spec §7.4 sentence; tests in `apps/finisherd/test/agent-builtin-rules.test.ts`.

## Next step
- Review, then merge into the integration branch; close #371 citing the merge commit.

## Blockers/questions
- None. `provider-requests.ts` untouched (only `denyMessage` imported).

## Last verification
- vitest (scratch config, cli-homes globalSetup only): agent-builtin-rules, agent-permissions, agent-tools, agent-file-tool-classes: 49 passed, 1 skipped.
- Without the wrapper, 5 of the 6 new tests fail (the unrelated-rule one passes, as it should).
- tsc -p apps/finisherd: clean. check-file-size, check-cloud-imports, check-module-escapes, check-strip-types, check-error-ledger: pass.
