# arch-303-read-cursors

## Goal
Arch D41 seen-rev plan Task 4 (#303): the server keeps agent/MCP read cursors
(`branch.seen` + `branch.seen.ack`, receipts) and stamps `tx.seenRev` on their writes.

## Status
- Done: fin-store `seen_summary` (branch/seen.rs), napi `branchSeen`, contracts, agent 0016,
  `read-cursors.ts`, `chain/seen.ts` stamp, handlers (`branch-seen.ts`), purge with the session.
- Open: e2e (two co-writers), specs (sub-project 7 §5.1/§5.5, sub-project 5), verification.

## Next step
- e2e test, spec edits, full verification, then branch `arch-303-plugin-seen` (Task 5).

## Blockers/questions
- The store does not judge `seenRev` yet: schema 9 (`Tx.seenRev`) + Task 3 live on
  `arch-d40-schema9`. The stamp's generation rides in the handler options
  (`ChainOptions.seen.seenGeneration`); Task 3 must pass it to the store (commit meta).
- Receipts use a per-process HMAC key: an ack after a restart moves nothing.
- Cursor rows of agent/MCP credentials without a session are never purged (no TTL, per plan).

## Last verification
- `cargo test -p fin-store --lib branch::seen` 5/5; vitest contracts, read-cursors 12/12,
  chain-seen 7/7; finisherd typecheck clean.
