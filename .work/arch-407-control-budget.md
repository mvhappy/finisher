# arch-407-control-budget
Goal: #407, control_store_budget listSince under load; found a real full scan in auth.audit.list {since}.
Status: fixed (two-tier id lower bound in Audit.list); budget made deterministic; plan + exactness tests.
Next step: loaded loop of control.test, full set, Codex review, land.
Blockers/questions: none.
Last verification: strict budget/plan/exactness pass; 23 audit-list test files 379 pass; finisherd typecheck ok.
