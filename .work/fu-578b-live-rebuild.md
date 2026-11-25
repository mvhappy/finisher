# fu-578b-live-rebuild (#578, part b; stacked on fu-578a-catching-up)

Goal: a server that keeps the project open rebuilds a database whose seed differs
without reopening it (spec 4 §3.8 "As built (#578, fin-store::rebuild::live)").

Status: rebuild/mod.rs split into build.rs + live.rs; Store::seed_rebuild_due,
take_due_seed_rebuild, SeedRebuild::run, finish_seed_rebuild (swap under the mutex);
fin-node auto.rs runs it when quiet, never beside the backup; long calls and close
cancel it. Spec and SEED_DIFFERS text updated (details.rebuild "due").

Next step: coordinator review of fu-578a + fu-578b; land 578a first (or both).

Blockers/questions: none.

Last verification: see the latest commit message.
