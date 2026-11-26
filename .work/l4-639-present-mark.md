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
- [ ] vitest media-hash-fill / media-legacy-relink (fin-node build), clippy both ways, full fin-store suite

## Next step
Run the open checks above; push.

## Blockers/questions
- Format number: decision said "format 4"; 4 is already U2 stage 2's. Built as 5 (coordinator to confirm).
- m0014 collides with U2 stage 3's planned m0014 (whichever merges second renumbers).

## Last verification
cargo test -p fin-core (all ok); fin-store lib + merge/migrations/format_v2-4/segment_cut/drops/export/import/present_marks ok; tsc finisherd ok
