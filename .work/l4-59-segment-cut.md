# l4-59-segment-cut

## Goal
Export cuts a segment before the first record that raises minReaderVersion (#59, spec 4 §4.8 item 3, audit SYNC-9).

## Status
- Built and tested; review round 1 fixed (cut once per chain version; compaction raises from the chain); awaiting re-review.

## Next step
- Merge into sp4c-edit-breadth; close #59 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- cargo test -p fin-store --no-fail-fast: 90 targets, 1215 passed, 0 failed.
- cargo clippy -p fin-store (--all-targets and lib) -D warnings: clean; cargo fmt --check: clean.
