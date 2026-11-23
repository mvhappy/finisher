# arch-309-undo-person

Goal: arch-subject plan Task 6 (#309, D44, D39): undo stacks per person across devices, agent sessions apart, riding the schema 8 -> 9 step. Stacked on `arch-303-seen-rev-field` (on `arch-d40-schema9`); merges with that stack, never after it.
Status: fin-core half done: `history/stack_key.rs` (`StackKey`, `stack_key`, `is_reserved_author`, `StackKey::of_record`, `written_for`), `StackRec.key`, `derive_stacks(own, key, merged_away)`, planners take `(key, author)` and write `stack` only off the author's own key; `NOTHING_TO_*` details gain `stack`; tests incl. `upgrade_v9_riders.rs`. Store, node, chain and `fin` not started; fin-store does not compile against the new signatures yet.
Next step: after A1's Task 9 (workspace compiles at 9), do the store/node/chain/`fin` half (plan steps 6.2, 6.3 rest, 6.5 outside fin-core, 6.6 Task 8 note):
- fin-store `history_ops/undo.rs` (import of `derive_stacks`, `plan_*`; `undo_stacks(branch, key)`; `HistoryReq.stack`), `history_ops/mod.rs` SQL `StackRec` literal needs `key` from `StackKey::of_record` (read the undo/redo record's `intent.stack`), `history_ops/stack_rows_tests.rs`.
- fin-node `parse_tx` refuses a client tx naming `stack` (and `subject`).
- finisherd: strip `stack` with `via`; refuse a reserved author (`is_reserved_author` rule) from an unstamped principal; check point 4's author list.
- `fin`: messages without the `FIN_AUTHOR` hint (`commands/history.rs`, `registry.rs`), D54 ledger.
- Commits 2 and 3 of step 6.7; schema-9 plan Task 8 gets the reader-contract point.
Blockers/questions:
- Core message changed: "the owner has nothing to undo on branch X" (agent: "<author> has nothing to ..."); fix text drops `$FIN_AUTHOR`. Store/CLI tests asserting the old text need updating.
Last verification: cargo test -p fin-core (FIN_SKIP_SERVER_TESTS=1) all passed; clippy -p fin-core --all-targets -D warnings ok; cargo fmt --check -p fin-core ok; check-file-size ok. Generated types unchanged (no schema type changed).
