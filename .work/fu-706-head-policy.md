# fu-706-head-policy

Goal: #706 — client policy judged only at the target head (owner ruling 2026-11-25).

Status: implemented; awaiting coordinator review and landing into sp4c-edit-breadth.

Open (spec "Still open"; ordinary work under the ruled invariant, not on #706's list;
fix item.insert first):
- item.insert: a client generator's notYet precedes its position and body checks.
- item.move: a generator's track-kind notYet precedes the members' locks and positions.
- transition.set: a pack kind's notYet precedes the duration fit.
- effect.add: a pack kind's notYet precedes its params' structural bounds.

Next step: review; on merge, file the open items as one Gitea issue and close #706.

Blockers/questions: none.

Last verification: cargo test -p fin-core (1608 passed); fin-store merge, pick,
additive*, newer_lease, seen_rev, tx_seen_rev (117 passed); clippy -p fin-core
--all-targets -D warnings clean; cargo fmt --check clean; gates 56/56.
