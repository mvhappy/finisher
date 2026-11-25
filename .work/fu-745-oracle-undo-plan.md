# fu-745-oracle-undo-plan

Goal: #745 — plan the seen-rev oracle's undos through history::plan_undo/plan_redo (mixed()), drop the stale-drop path; count planner refusals.

Status: History (seen_oracle/history.rs: Log + shadow MemLog) plans undos/redos; mixed() uses it; fixed cases added. Sweep and floors pending.

Next step: sweep seeds 1-200 x 4096 (measure_shares), re-measure floors, update constants/comments.

Blockers/questions: none.

Last verification: seen_rev_props (release) 94 passed.
