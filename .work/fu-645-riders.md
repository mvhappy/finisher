# fu-645-riders

Goal: #645 riders: subject_id_ok unwired; events/intent.rs ignores seenRev/stack/subject.

Status: stopped before code; both points are contract choices the specs leave open.

Blockers/questions (owner):
- subject_id_ok: the subject plan defers a persisted subject on records to the identity
  seam. Options: (1, recommended) leave unwired until the seam, and add a shared ok/bad
  fixture both Rust subject_id_ok and contracts' SubjectIdSchema test against; (2) record
  decode refuses a malformed intent.subject INVALID_FORMAT (new format rule); (3) store
  check_shape refuses one INVALID_OP (dead today: parse_tx refuses every subject).
- log.commit intent: kinds.rs says a changed payload is kv + 1 and older kvs are not read.
  Options: (A, recommended) journal seenRev raw and stack keyed (as the author is), bump
  log.commit to v3, read v2 through LEGACY_KINDS (agent.toolCall precedent); subject stays
  out until the seam; (B) same, keep v2 (breaks the kv rule); (C) journal neither and
  document that the builder reads them from the op log by txId (a refused write's seenRev
  is then lost: refusals are not in the log).

Out of scope here (still in #645): may a live session redo a person's rollback;
RESERVED_TRANSITION_KINDS agreement test after #315.

Next step: owner picks; then test-first in fin-core (events_intent.rs, tx_fields.rs),
pnpm regen, gates.

Last verification: none (no code changed).
