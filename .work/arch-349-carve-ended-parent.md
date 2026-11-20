# arch-349-carve-ended-parent
Goal: #349 a child recorded after its parent's end is SESSION_ENDED (DbLedger.carve checks the parent's status in createSession's transaction).
Status: plan decided (design review 2026-11-20); implementation next.
Next step: tests first, store-tables.ts DbLedger.carve, carve.ts header line, spec sub-project 7 §13.1.
Blockers/questions: none.
Last verification: none yet.
