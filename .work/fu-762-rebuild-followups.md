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

Stay open on #762 (ruled): over-refusal of a branch forked below the seed's seq.

Review findings (approved; fixed in branch, each test failed first):
- [x] tests: fin-node DISCONNECTED -> fatal -> maintenance stops; finisherd evict + reopen;
  backup reap-while-Busy reported once (new test hooks: reconnect fault, reap hold, counts)
- [x] open-time rebuild ran fileWork twice: one run per project (wiring.ts)
- [x] status while disconnected: readOnly DISCONNECTED
- [x] hashNow on a CATCHING_UP branch refused up front; spec 4 §3.8 updated
- [x] owner ruling 2026-11-25: disk-full / transient I/O seed rebuild failures retry with
  backoff (60 s doubling to 30 min); deterministic ones stay seedRebuildFailed

Next step: push to home once the Gitea token works, then land.
Blockers/questions: git push to home refused the gt token ("Failed to authenticate user").
Last verification: fin-store seed/rebuild targets + lib, fin-node, clippy -D warnings,
fmt, vitest fin-node storage (33), finisherd storage (23), hash-fill + file-work (17),
finisherd tsc, gates 57/57.
