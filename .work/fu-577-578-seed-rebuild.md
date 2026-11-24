# fu-577-578-seed-rebuild

**Goal:** #577 (differing `.fsnap` reseeds every fresh database) and #578 (an open project keeps
serving a differing seed's state until the next open), both #384 follow-ups.

**Status**
- #577 done and accepted (supersede, nothing moved; spec 4 §3.4, §3.8, §3.9). Tests:
  `tests/seed_supersede.rs`, `tests/seed_supersede_light.rs`.
- #578: only its test gaps are done (`branch/replay_tests.rs`); keep #578 open.
- Integration (`sp4c-edit-breadth`) merged in.

**Next step:** land the branch; file the open items below as Gitea issues at the merge.

**Open items** (one issue each)
- #578: owner decision pending: rebuild while the project stays open (refuse writes before the swap?).
- Untested: the supersede's and phase 1's skip of a snapshot above the cap (a 256 MiB state).
- fin-node's test-hook names have no entry for `TickPoint::CompactSnapshotWrite` (finisherd tests cannot hold the snapshot fence).

**Blockers/questions**
- None for #577; #578 waits on the owner (above).

**Last verification:** merged tree: `cargo test -p fin-store --no-fail-fast` 1141 passed, 2 failed
(known `scan::non_utf8_names_are_foreign`; `guard::end_credential_waits_for_writes_in_flight`
flaky under load, 2 of 6 alone, not this branch); `cargo test -p fin-node` 325 passed; clippy
clean; gates 54 of 55 (`check-typecheck` fails on integration itself: exports-pin.test.ts).
