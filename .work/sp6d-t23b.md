# sp6d-t23b: 6D Task 23b (graphic layers at look)

## Goal
Graphic layers draw at `media.look` with only bound slots set, one slot document per frame
key, any thorvg refusal the layer's `TEMPLATE_INVALID {reason: slots}`.

## Status
- e616f9b6 review fixes (B1, O1, S1) confirmed by the second review.
- Second review's S-1, O-a, O-b done in this commit: `Prepared::bound` counts only a
  property's `sid` (beside `k`) or an image asset's, as thorvg 1.1.3 registers them;
  `slot_key` is tested directly, with a declared but unbound text slot; an unbound image
  slot's missing asset is never read.

## Next step
- Owner review of this commit, then merge into the 6D integration branch.

## Blockers/questions
- Residual: a property of something thorvg skips unparsed (Twist, Merge Paths, unknown shape
  types) counts as bound; alone it fails the look though `media.templateCheck` passes
  (documented in `lottie/sids.rs`). Mirroring thorvg's reach would close it.

## Last verification
- `cargo test -p fin-graphics -p fin-workers --no-fail-fast` (software GPU): all pass but
  media_captions (font cache missing on the host) and svt-av1 `ENCODER_HUNG` under load in
  media_proxy/media_thumbs (both pass on rerun).
- `cargo clippy -p fin-graphics -p fin-workers --all-targets -- -D warnings`: clean.
- `node scripts/gates.mjs`: all 37 passed.
