# ag1-371-builtin-rules

## Goal
Issue #371: the built-in harness's workspace tools (`workspace_read|write|list`) are decided by the provider permissions (path rules) before they run: deny is a tool error, ask a `provider` card the call waits on, allow runs.

## Status
- Done: `builtin/workspace-rules.ts` (`ruledWorkspaceTools`, `builtinExecutor` used by `wiring.ts`), `builtin/workspace-names.ts` (workspace-relative card names), spec §7.4.
- Review fixes done: wait cap no longer denies (the call watches its card), withdrawn cards on abort or a failed wait, retryable errors when no card opens, no host path on cards, remember writes the decided name.
- Re-review fixes done: paths decided as the tool opens them (`\`, `.`; absolute/`..` refused before any card), shared cards withdrawn only by their last waiter, `fin` waits poll past the cap, retryable rule-read errors, `storedOutcome` honours `expiresAt`.
- Second re-review fixes done: input rebuilt from the tool's own fields (no decoy `file_path`), white space around a path or segment refused, INTERNAL errors by code only, run-closed expiry is `SESSION_INTERRUPTED`, shared-card waiters counted from before the ask.
- Third re-review fixes done: paths reach the rules as `./a/b` (a leading `~` is the workspace's folder), an expired card is expired by its call, card names fold as the file system does, retryable results carry `fin`'s exit code.
- Fourth re-review fixes done: card names use `/` on every OS (Windows), a `null` field is absent, `fin` waits expire an on-time-expired card and read an expiry after an abort as `SESSION_INTERRUPTED`.
- Fifth re-check fixes done: Windows card names and remembered rules use the rules' `/` spelling, an abort withdraws past-expiry cards, Windows trailing-dot names refused.

## Next step
- Re-review, then merge into the integration branch; close #371 citing the merge commit.
- Follow-up issue (coordinator): `fin` calls and the frame reader reach workspace files outside the path rules (review point 5).

## Blockers/questions
- None. `provider-requests.ts` untouched (only `denyMessage` imported; its default branch has no "Do not retry").

## Last verification
- vitest (scratch config, cli-homes globalSetup only): agent-builtin-rules (39), agent-permissions, agent-path-rules, agent-remember-lift: 108 passed.
- Red check: 5 tests failed before the fifth re-check's fixes.
- tsc -p apps/finisherd; check-file-size, check-cloud-imports, check-module-escapes, check-strip-types, check-error-ledger.
