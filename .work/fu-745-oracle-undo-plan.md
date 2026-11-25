# fu-745-oracle-undo-plan

Goal: #745 — plan the seen-rev oracle's undos through history::plan_undo/plan_redo (mixed()), drop the stale-drop path; count planner refusals.

Status: done, awaiting coordinator review. mixed() plans undos via seen_oracle/history.rs (Log + shadow MemLog); REFUSED_MAX replaces STALE_MAX; LINKED_CHECKED re-measured.

Next step: review; on merge, close #745 citing the merge commit.

Blockers/questions: none.

Last verification: measure_shares seeds 1-200 x 4096, 800/800 runs pass; cargo test -p fin-core --features test-hooks 1632 passed; clippy -D warnings clean; fmt clean.
