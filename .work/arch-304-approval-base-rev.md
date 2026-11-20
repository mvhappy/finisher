# arch-304-approval-base-rev (#304)

Goal: approval grants do not hash the base rev (arch D41); plan Task #304.
Status: TX_FIELDS without baseRev; tests (approvals, grants e2e) green; spec §7.3 note.
Next step: typecheck/lint, full set, Codex review, land.
Blockers/questions: none.
Last verification: vitest agent-grants + agent-approvals: 42 passed.
