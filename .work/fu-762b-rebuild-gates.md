# fu-762b-rebuild-gates
Goal: #762 open items: folder_io_gate (try_reconnect), Windows seed_live_rebuild LEASE_LOST, ROLLBACK TO change count.
Status: all three done; not merged; #762 stays open until the merge.
Next step: review, Windows run of seed_live_rebuild, merge into sp4c-edit-breadth.
Blockers/questions: base has generated-types drift from 6f6b4778f (pnpm gates fails on it, not this branch).
Last verification: fin-store lib 247/248 (summary_query_is_bounded LEASE_LOST at load 50+; passed 2/2 rerun at load 25), integration 1044/1044, doc ok; clippy linux + windows-gnu clean; fmt clean; gates 56/57 (drift above).
