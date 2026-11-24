# fu-577-578-seed-rebuild

**Goal:** #577 (differing `.fsnap` reseeds every fresh database) and #578 (an open project keeps
serving a differing seed's state until the next open), both #384 follow-ups.

**Status**
- #578 test gaps covered (`branch/replay_tests.rs`): `diffs::step` on a forked child, a seq
  gap at an interval end, the tick's poll-only retry after a failed step. All pass on the
  existing code (no fix needed there).
- #577 blocked: spec 4 §3.8 says the differing `.fsnap` stays; nothing settles retiring,
  moving or superseding it. Options reported to the owner.
- #578 rebuild-while-open blocked: the issue's sketch (automatic `Store::rebuild` when quiet)
  takes the store out, which spec 4 §3.10 forbids for automatic maintenance (never
  `ENGINE_BUSY`). Options reported to the owner.

**Next step:** implement the options the owner picks for #577 and #578.

**Blockers/questions**
- #577: supersede with a fresh `.fsnap` vs set the differing one aside vs record rejected
  hashes (see report).
- #578: off-store build + brief swap vs automatic long call (amend §3.10) vs keep next open.

**Last verification:** `cargo test -p fin-store` 998 passed, 1 known failure
(`scan::non_utf8_names_are_foreign`); clippy `-D warnings` clean; `node scripts/gates.mjs`
all 55 passed.
