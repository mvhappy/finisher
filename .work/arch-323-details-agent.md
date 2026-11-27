# arch-323-details-agent

Goal: D51 Task 4b (#323): typed, closed details for the 51 `agent` error codes.

## Status
- Rows typed in `crates/fin-errors/src/codes/agent/{sessions,approvals,providers,sandbox}.rs`; 3 stay Open.
- DETAIL_KEYS +64; regen and typecheck clean.

## Next step
- Strict-mode vitest batches over the agent tests; strict `fin` cli tests; plan's 4b "As built" line.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-errors, fin-core events, fin catalogue_details, fin-probe: ok; pnpm -r typecheck: ok.
