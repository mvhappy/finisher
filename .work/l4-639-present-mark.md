# l4-639-present-mark (#639, owner decision 2026-11-26 option 1)

## Goal
Merge-time `present` mark (record kind, record/segment format 5) that counts as the merge; no
server file facts on merged branches; stuck branches recover on their next merge.

## Status
- Built and reviewed (Opus review B1 + nits fixed: include-limited merges mark, roots from link
  rows, from_branch index, pack label check, store-side activeOnly guard, spec stage 3 -> m0015).

## Next step
Coordinator re-review; merge into sp4c-edit-breadth. Not merged, #639 not closed.

## Blockers/questions
none

## Last verification
cargo test -p fin-core ok; cargo test -p fin-store (full) 1282 passed; fin-node meta ok;
clippy -D warnings native (core/store/fin/fin-node/fin-wasm all-targets, test-hooks) + wasm32
fin-wasm ok; pnpm regen fixpoint (no diff); tsc finisherd ok; vitest media-hash-fill,
media-legacy-relink, reviews-auto-merge, reviews-workflow 95/95
