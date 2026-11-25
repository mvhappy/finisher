# fu-762-rebuild-followups

Goal: the non-owner items of #762 (seed rebuild follow-ups of #578).

Status:
- [x] 1 failed reconnect after a swap: refusing stand-in, ticks fail DB_ERROR
- [ ] 2 hash-fill / legacy-relink retry after CATCHING_UP
- [x] 3 old SEED_DIFFERS / SEED_UNCOMPARED keys in DETAIL_KEYS
- [ ] 4 fin-node backup slot keeps a finished result
- [ ] 5 vitest global setup honours CARGO_TARGET_DIR
- [ ] 6 ROLLBACK TO counted toward the swap's change count (optional)

Stay open on #762 (owner question / ruled): transient disk-full/I/O failures becoming
permanent seedRebuildFailed; over-refusal of a branch forked below the seed's seq.

Next step: item 4.
Blockers/questions: none.
Last verification: cargo test -p fin-store --test seed_live_rebuild (8 passed).
