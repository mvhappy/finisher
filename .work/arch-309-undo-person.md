# arch-309-undo-person

Goal: arch-subject plan Task 6 (#309, D44, D39): undo stacks per person across devices, agent sessions apart, riding the schema 8 -> 9 step. Stacked on `arch-303-seen-rev-field` (on `arch-d40-schema9`); merges with that stack, never after it.
Status: fin-core, store, native, chain and `fin` halves done (steps 6.1-6.5, 6.7). Last commit `fix(store): the SQL stack projection reads the record's stack` edits A1's `history_ops/mod.rs` (one SQL column): drop or move it if A1 objects; without it fin-store does not compile against `StackRec.key`.
Next step:
- A1: regenerate `packages/core-types` (Tx `stack`/`subject`); check-generated-types fails until then.
- Step 6.6: schema-9 plan Task 8 point ("9's reader contract: undo stacks per person (`stack_key`), member `Tx.stack`") and the fixture note (fixture exists: fin-core `upgrade_golden/riders`).
- D51/D54 ledgers: new refusal `INVALID_REQUEST {field: author, reason: reservedAuthor}`; NOTHING_TO_* `details.stack`; `fin` undo/redo summaries and fix text ("your edits on this branch (every device)").
- Task 7 (rollback as the person acting) sets `HistoryReq.stack` from `agent/rollback.ts`.
- This branch merged `home/arch-d40-schema9` (asset locations) to run the fin and finisherd tests; agent test support now makes session roots through the registry (`test/support/agent-open.ts` `useRegistry`).
Blockers/questions:
- Collisions: `fin/src/registry.rs` with `arch-325-*` (moves core command rows out); `chain/chain.ts` with `arch-242-person-present`; `props_devices.rs` with `fu-s1-524`; store tests and `tasks.rs` with `arch-314-generator-member` (schema-9 sibling).
- Pre-existing at this base, not this branch: chain.test.ts "dangling or swapped symlink" expects `fp1:`; tsc errors in media tests (schema-9 `onBranch` roots); fin cli_asset_add/cli_batch/cli_online asset `location`, rpc_contract captured frame at schema 2; agent vitest cases whose fixtures commit `asset.add` without `location`; hooks-chain handlers.ts budget (601 lines after the schema-9 merge).
Last verification: cargo test -p fin-core -p fin-store -p fin-node -p fin; clippy (those crates, all targets, -D warnings) and fmt clean; vitest history/stamped-author/chain (61/62, the fp1 case above); the 52 agent-support vitest files fail only the pre-existing cases above.
