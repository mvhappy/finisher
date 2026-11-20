# arch-342-rules-no-reopen

- Goal: #342, command rules resolve `where` only for rules that can decide the call; no engine reopen for `project.list`.
- Status: fix + test in `apps/finisherd/src/agent/rules.ts`, `test/agent-rules.test.ts`; design decided (plan Task 1), spec §7.2 note added (parked spec file: one additive bullet).
- Next step: confirm test fails on old code, full set, Codex review, land.
- Blockers/questions: none.
- Last verification: pending (fin-node native build running).
