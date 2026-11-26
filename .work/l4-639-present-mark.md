# l4-639-present-mark (#639, owner decision 2026-11-26 option 1)

## Goal
Merge-time `present` mark (new record kind) that counts as the merge; format step (5: 4 is taken by
U2 stage 2's one format); no server file facts on merged branches; stuck branches recover on next merge.

## Status
- [x] fin-core: RecordKind::Present, Link::Present, record format 5, Roots.marked, left_to_merge, plan marks
- [x] fin-store: link rows, present_on, merged pairs, Touched, merged_away, merge write, retry, authority
- [x] fin-store: segment/export version 5, DB m0014 (breaking, version + partial index)
- [x] finisherd: legacy-relink + hash-fill skip merged/archived branches (automatic paths)
- [x] spec: arch D40 row, spec 4 §4.1/§4.2/§4.9.2/§5.7

## Next step
Coordinator review; confirm format 5 (see below). Not merged, #639 not closed.

## Blockers/questions
- Format number: decision said "format 4"; 4 is already U2 stage 2's. Built as 5 (coordinator to confirm).
- m0014 collides with U2 stage 3's planned m0014 (whichever merges second renumbers).

## Last verification
cargo test -p fin-core ok; cargo test -p fin-store (full) ok; clippy -D warnings native all-targets
(+test-hooks) and fin-wasm wasm32 ok; tsc finisherd ok; vitest media-hash-fill + media-legacy-relink 28/28
