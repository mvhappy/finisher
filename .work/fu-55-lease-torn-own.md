# fu-55-lease-torn-own

Goal: #55 (with folded-in #56 and #57): a torn own lease record is rewritten by the heartbeat
while no claim above ours exists; the no-hard-links first publish leaves an empty name, never
a short record, after a crash; our own claim that landed with an error is kept, not orphaned.
Status: built; spec 4 §3.5 updated; tests in crates/fin-store/tests/lease_torn.rs.
Next step: review and merge; then close #55 citing the merge commit.
Blockers/questions: none.
Last verification: cargo test -p fin-store (1289 pass, after merging sp4c-edit-breadth); pnpm gates (57 passed).
