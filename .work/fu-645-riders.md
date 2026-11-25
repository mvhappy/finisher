# fu-645-riders

Goal: #645 riders, as decided (judge, 2026-11-25): point 1 option (1), point 2 option (A).

Status: built, awaiting review/merge into sp4c-edit-breadth.
- subject_id_ok unwired until the seam (#658); shared list
  crates/fin-core/tests/data/subject-ids.json tested by tx_fields.rs and principal-is.test.ts.
- log.commit v3: IntentTx gains seenRev (as stamped) and stack (keyed as the author); no
  subject. v2 lines read as v3 (LEGACY_KINDS, v3's type and schema); validate refuses v2.

- Review (Opus 5.5) fixed: legacy kinds' content paths are cached (redact.rs); a sender
  may not record a read-only version (require_current in prepare_value); stack wording
  (agent stacks hash as their author, owner as its name), now a doc comment.

Next step: review, merge. Generated contracts (fin-core.schema.json, index.ts) are also
changed by other open branches: resolve with pnpm regen --merge.

Out of scope (still in #645): may a live session redo a person's rollback;
RESERVED_TRANSITION_KINDS agreement test after #315.

Blockers/questions: none.

Last verification: cargo test -p fin-core -p fin-journal (all pass); clippy -D warnings
clean; vitest fin-node journal-sources + journal, contracts principal-is (49 pass).
