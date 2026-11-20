# arch-349-carve-ended-parent
Goal: #349 a child recorded after its parent's end is SESSION_ENDED (DbLedger.carve checks the parent's status in createSession's transaction).
Status: implemented and tested: the status check in store-tables.ts, a carve.ts header line, the spec 7 §13.1 note, and the plan's Why reworded. The failed-spawn branch cleanup (credentials.ts `unmade`) archives as a system actor limited to that branch, denying protected branches, reading the protected list and writing under the project's policy gate held shared (ReviewPort `underPolicy`).
Next step: review; land.
Blockers/questions: none.
Last verification: vitest agent-subagents, agent-carve, agent-cowriter-review, agent-review-link, agent-archive-policy green; finisherd typecheck, file-size, diff --check clean.
