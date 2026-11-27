# u2s3-t8-readonly-branch
Goal: U2 stage 3 Task 8, read-only per branch in the store (no wire change).
Status: built; outside callers moved to read_only_for(MAIN). Opus review pending.
Next step: review, fixes, fin-node storage/history TS tests, re-merge integration, land; then tell Lane E nothing (Task 9 is the handoff).
Blockers/questions: none.
Last verification: fin-store lease set 406 pass, --lib 275, lease_status+branch_scope 13; clippy fin-store, fin-node, xhost clean.
