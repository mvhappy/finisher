# arch-303-read-cursors

## Goal
Arch D41 seen-rev plan Task 4 (#303): the server keeps agent/MCP read cursors
(`branch.seen` + `branch.seen.ack`, receipts) and stamps `seenRev` on their writes.

## Status
- Done and verified; Task 5 continues on `arch-303-plugin-seen`.

## Next step
- Review, then merge into `sp4c-edit-breadth` after Task 5.

## Blockers/questions
- Integration's `Tx` refuses unknown fields: the stamp rides only in the handler options
  (`ChainOptions.seen`) and `chain/seen.ts` `STORE_TAKES_SEEN_REV` is false. Schema 9 +
  Task 3 must flip it, add `TX_SEEN_REV_CAPABILITY` to `SERVER_FEATURES`, pass
  `seenGeneration` to the store (commit meta) and turn on the e2e `todo`.
- Receipts use a per-process HMAC key: an ack after a restart moves nothing.
- Cursor rows of agent/MCP credentials without a session are never purged (no TTL).

## Last verification
- vitest (39 files: read-cursors, chain-seen, agent-session*, chain, diagnostics, agent-store,
  credentials, agent-cowriter, contracts, ...) 392 pass; finisherd typecheck clean;
  `cargo test -p fin-store -p fin-node` pass; clippy -D warnings clean; gates 54/54.
