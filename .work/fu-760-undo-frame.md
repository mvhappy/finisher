# fu-760-undo-frame

## Goal
#760: the e2e history scenario's step 14 write (seen-rev judged) passes, with an oracle proof.

## Status
- Reproduced in `crates/fin-store/tests/seen_history.rs` (ignored until the ruling below).
- Root cause: her own merge/pick copies are compared (#746 copy exclusion). The step 6 merge
  copy stops `seenThrough`, so her cursor stays at rev 6; at step 14 every own record since
  is in the window. First hit: her `undo --to` (rev 14, above the copy). With the undo
  refinement prototyped, the next hit is the try-keep copy (rev 16).
- Undo/redo/revert refinement alone does not fix step 14. Letting her copies be frames
  (no compared record below) alone does: but a copy names the merging author, not its
  source's, so the judge cannot tell a copy of her record from a copy of bob's.

## Next step
- Judge ruling on copies of her own records (options in the coordinator report), then
  implement test-first, oracle cases, sweep, spec D41 and sp4 §4.3.

## Blockers/questions
- Copy rule needs a judge decision (source author/judged facts are not in the window).

## Last verification
- `cargo test -p fin-store --features test-hooks --test seen_history -- --include-ignored`:
  fails as described (seenRev 6, MOVED_SINCE_SEEN naming rev 14). Clippy clean on the test.
