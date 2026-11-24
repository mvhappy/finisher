# arch-303-seen-fixes

## Goal
Review fixes for the seen-rev judgment (#303 Task 2): `rebase/{seen,seen_entity,seen_pos,seen_end}.rs`.

## Status
- Done, tested: unseen start trim vs effect keyframe offsets (read as sent, before
  canonicalization); a restore no longer erases an earlier removal (`REMOVED`); `effect.add`
  and a split are no anchor move; `since` holds the causing entries; deleted address at the
  same time is `MOVED_SINCE_SEEN`; a trim that grew the last item is no append; mixed
  ripple/overwrite appends pass (#582's mixed-append half); `seen_entity_conflicts` for a
  failed fresh apply; `Window::mode` (explicit apply mode, `None` infers); `remap_conflict`
  shifts narrowed to the tracks of the items an op names.

## Next step
- Task 3 (store): pass `Window::mode` with the mode it applied in; call
  `seen_entity_conflicts(tx, k, window)` when the fresh apply of op `k` fails.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-core`, clippy `--all-targets -D warnings`, `cargo fmt --check`,
  `node scripts/check-file-size.mjs`: green.
