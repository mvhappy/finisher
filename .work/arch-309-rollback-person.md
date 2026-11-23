# arch-309-rollback-person

Goal: arch-subject plan Task 7 (#309, D44, design point 8): a rollback's undo and redo records carry the caller's author and `stack` = the session's author. Stacked on `arch-309-undo-person` (Task 6); merges with that stack, never before it.
Status: done. `agent/rollback.ts` `#write` passes `author: stampedAuthor(by, parent-session hook) ?? authorOf(by)` and `stack: sessionAuthor(s)` on the internal `registry.history` call (no chain, so no client strip); guard unchanged (the session's reach). Step 7.1 tests in `agent-rollback.test.ts`; agent spec §5.3 D44 note amended (Task 8.3's §5.3 part).
Next step:
- Task 8.3's other parts (sub-project 4 §4.5/§4.9.6, arch §6.4, control-plane §4.4; mark D44 built) with Task 6's owner, then 8.4: close #309 citing the merge; open an issue "may a live session redo a person's rollback".
Blockers/questions:
- None on this branch. Pre-existing at the base (`bbd8c5209`): check-generated-types (core-types not regenerated, A1), check-typecheck (schema-9 media tests), cargo deny RUSTSEC-2026-0592 (zbus via keyring).
Last verification: vitest agent-rollback, agent-rollback-plan, agent-reach, history: 4 files, 49 tests passed. `node scripts/gates.mjs`: 47 of 50 pass; the 3 failures are the pre-existing ones above (file-size passes: handlers.ts is 600 here).
