# fu-577-578-seed-rebuild

**Goal:** #577 (differing `.fsnap` reseeds every fresh database) and #578 (an open project keeps
serving a differing seed's state until the next open), both #384 follow-ups.

**Status**
- #577 built per the design ruling (supersede, nothing moved): seeding skips a seq whose
  snapshots disagree (`import/records.rs`); compaction waits on a seed (`diffs::rests_on_seed`,
  reason `seed`, both phases); phase 1 step 4 uses a matching snapshot or writes its own
  (`compact/snapshot.rs`); the holder's supersede step (`compact/supersede.rs`). Spec §3.4,
  §3.8, §3.9 amended. Tests: `tests/seed_supersede.rs`.
- #578: test gaps covered (`branch/replay_tests.rs`); the rebuild-while-open part waits for an
  owner decision (whether writes are refused before the swap). Keep #578 open.

- Review fixes (B1, B2, S1-S3, O1, O2, O4, spec step 4) done: one-unit runs no longer lose
  their unit to an idle claim-set step; a due check's name change carries to the run.

**Next step:** re-review of #577; then #578 once the owner decides.

- Untested: the supersede's skip of a snapshot above the cap (256 MiB state); the partial
  skip shares its path and is tested.

**Blockers/questions**
- #578: owner decision pending (refuse writes before the swap?).

**Last verification:** `cargo test -p fin-store --no-fail-fast` 1131 passed, 1 known host
failure (`scan::non_utf8_names_are_foreign`); `cargo test -p fin-node --no-fail-fast` 319
passed; clippy `-D warnings` on fin-store and fin-node clean; `node scripts/gates.mjs` all 55.
