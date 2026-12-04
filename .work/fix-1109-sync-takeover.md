# fix-1109-sync-takeover

## Goal
Fix flaky fin-store integration_lease::takeover_on_a_sync_folder_needs_confirmation (#1109).

## Status
- Fixed in FakeClock (test clock): a probe's server time is the fake clock's own now, not the
  mtime shifted by real time read after the probe's fsync (a slow probe lagged > 1 s and was
  rejected, so the last round did not count: HeldElsewhere instead of Stale).
- Reproduced with a 1.2 s sleep injected after the last round's probe write (fails before,
  passes after); the injection is not committed.

## Next step
- Lane A: review, then submit to the land queue; close #1109 after the merge.

## Blockers/questions
- None.

## Last verification
- Test 30x in a row: 30 passed. cargo test -p fin-store: 1574 passed, 4 ignored.
- cargo fmt --check -p fin-store, cargo clippy -p fin-store --tests -D warnings, check-file-size: clean.
