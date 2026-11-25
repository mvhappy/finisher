# fu-762-rebuild-followups

Goal: the non-owner items of #762 (seed rebuild follow-ups of #578).

Status:
- [x] 1 failed reconnect after a swap: refusing stand-in, ticks fail DB_ERROR
- [x] 2 hash-fill / legacy-relink retry after CATCHING_UP
- [x] 3 old SEED_DIFFERS / SEED_UNCOMPARED keys in DETAIL_KEYS
- [x] 4 fin-node backup slot keeps a finished result
- [x] 5 vitest setup: nothing built in the checkout with CARGO_TARGET_DIR set
- [ ] 6 ROLLBACK TO counted toward the swap's change count: left (diffs.rs savepoint has
  no access to the store's Commits; needless discard only), stays on #762

Stay open on #762 (owner question / ruled): transient disk-full/I/O failures becoming
permanent seedRebuildFailed; over-refusal of a branch forked below the seed's seq.

Review (approved, ab1f8d156 fixed the fatal check and the spec). New issue at landing:
- tests: fin-node DISCONNECTED -> fatal -> maintenance stops; finisherd evict + reopen;
  backup reap-while-Busy (pause_ms + long_call_delay)
- open-time rebuild runs fileWork twice (onOpened + onRebuilt): extra reads only
- status while disconnected shows an empty writable project; hashNow on a catching-up
  branch should refuse up front (PROJECT_READ_ONLY CATCHING_UP)

Next step: push to home once the Gitea token works, then land.
Blockers/questions: git push to home refused the gt token ("Failed to authenticate user").
Last verification: fin-store seed/rebuild targets + lib, fin-node, fin-core names, clippy
-D warnings, fmt, 4 vitest files (53), finisherd tsc, gates 57/57.
