# arch-309-rollback-person

Goal: arch-subject plan Task 7 (#309, D44, design point 8): a rollback's undo and redo records carry the caller's author and `stack` = the session's author. Stacked on `arch-309-undo-person` (Task 6); merges with that stack, never before it.
Status: Task 7 built (`agent/rollback.ts` `#write`: caller's author, `stack: sessionAuthor(s)`). Review follow-ups done: fin-store undo/redo retry compares the stack (`same_stack`, IDEM_KEY_REUSED); rollback test names. Review blocker B1 open (below).
Next step:
- B1: review scope matches entries by `author` (`reviews/plan.ts` `scopeOf` covers and strictness, `foreignOrigins`; `agent/review-link.ts` `#readyAtEnd`). A parent's rollback U (parent's author, child's stack) makes the child's item strict and leaves U out of `origins`, so a merge copies A and B without U. Fix needs the record's stack on `ReviewEntry` (`StackKey::of_record`); it is a fin-core type generated into core-types (`deny_unknown_fields`), so the approach awaits a decision. Tests: parent rollback then child merge; person rollback with the item already strict.
- Task 8.3's other parts (sub-project 4 §4.5/§4.9.6, arch §6.4, control-plane §4.4; mark D44 built) with Task 6's owner, then 8.4: close #309 citing the merge; open an issue "may a live session redo a person's rollback".
Blockers/questions:
- B1 approach (Rust `ReviewEntry.stack` plus core-types regeneration, or a server-side lookup of undo/redo entries' stacks).
- Pre-existing at the base: check-generated-types (core-types not regenerated, A1), check-typecheck (schema-9 media tests), cargo deny RUSTSEC-2026-0592 (zbus via keyring).
Last verification: cargo test -p fin-store --test undo 21/21, clippy -D warnings and fmt clean; check-file-size ok; vitest agent-rollback, agent-rollback-plan, agent-reach, history pass; reviews-authors (50) and reviews-auto-merge (20) fail in fixtures on schema 9 (`asset.add` path, schema version 2), pre-existing.
