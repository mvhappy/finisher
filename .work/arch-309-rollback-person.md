# arch-309-rollback-person

Goal: arch-subject plan Task 7 (#309, D44, design point 8): a rollback's undo and redo records carry the caller's author and `stack` = the session's author. Stacked on `arch-309-undo-person` (Task 6); merges with that stack, never before it.
Status: Task 7 built (`agent/rollback.ts` `#write`: caller's author, `stack: sessionAuthor(s)`). Review fixes done: B1 (review scope follows `ownerOf` = the record's stack, else its author: fin-core `ReviewEntry.stack`, finisherd `scopeOf`, `foreignOrigins`, `#readyAtEnd`); fin-store retry compares the stack; rollback test names; merged-root archive counts writers by `ownerOf`. Base: arch-d40-schema9 (A1 batch 1, via arch-309-undo-person).
Next step:
- Re-review, then merge with the `arch-309-undo-person` stack.
- `packages/core-types` lacks `ReviewEntry.stack` until A1 regenerates it (Task 10); then drop the `Entry` intersection in `reviews/plan.ts`.
- Task 8.3's other parts (sub-project 4 §4.5/§4.9.6, arch §6.4, control-plane §4.4; mark D44 built) with Task 6's owner, then 8.4: close #309 citing the merge; open an issue "may a live session redo a person's rollback".
Blockers/questions:
- Pre-existing at the base: check-generated-types (core-types not regenerated, A1), check-typecheck (schema-9 media tests), cargo deny RUSTSEC-2026-0592 (zbus via keyring).
Last verification (after the schema-9 merge): cargo test -p fin-core -p fin-store -p fin-node 2414 passed, 0 failed; clippy -D warnings and fmt clean; vitest agent-rollback, agent-rollback-plan, agent-reach, history, agent-review-link, agent-cowriter-review, agent-auto-merge: 7 files, 132 passed; tsc clean for touched files; check-file-size ok.
