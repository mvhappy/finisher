# arch-349-carve-ended-parent
Goal: #349 a child recorded after its parent's end is SESSION_ENDED (DbLedger.carve checks the parent's status in createSession's transaction).
Status: implemented and tested (store-tables.ts, carve.ts header, spec 7 §13.1 note, tests in agent-subagents and agent-carve).
Next step: review; decide the follow-up below.
Blockers/questions: none. Resolved: openSession's failure path (`unmade`) archives the spawn's branch with the caller's guard; for a spawn racing its own parent's end that credential is revoked, so the archive fails (CREDENTIAL_REVOKED, ignored) and the made branch stays active. Needs an issue/decision (archive under a server meta).
Last verification: vitest agent-subagents, agent-carve, agent-cowriter-review, agent-review-link green; finisherd typecheck, file-size, diff --check clean.
