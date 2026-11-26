# fu-55-lease-torn-own

Goal: #55 (with folded-in #56): a torn own lease record is rewritten by the heartbeat while no
claim above ours exists; the no-hard-links first publish leaves an empty name, never a short
record, after a crash.
Status: built; spec 4 §3.5 updated; tests in crates/fin-store/tests/lease_torn.rs.
Next step: review and merge; then close #55 citing the merge commit.
Blockers/questions: #57 (folded into #55: our own orphan claim after a create_new that landed
but reported an error) is not part of this branch.
Last verification: cargo test -p fin-store (all pass); pnpm gates (57 passed).
