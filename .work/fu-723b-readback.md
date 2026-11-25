# fu-723b-readback

## Goal
#723 cause B (placement seed 105): a position read back through a removal and put-back of
one range in one record (in one op, or over an undo's `item.remove` and `item.restore`)
lands at the range's end, another cut. Both read-backs, `seen_pos::back` and the oracle's
`unshifted`, skip such a pair. No "changed overall" rule (rejected by the design judge).
First of three stacked branches: B, then `fu-723a-cut` (A), then `fu-723c-own-frame` (C).

## Status
- `seen_pos::read_back` skips the pair; `back` uses it; unit test in `seen_pos`.
- Oracle `read_back` in `tests/seen_oracle/mod.rs`, used by `unshifted`.
- Case 105 in `tests/seen_oracle/cases_723.rs` asserts `Checked`.

## Next step
Review, then merge into `sp4c-edit-breadth` before or with `fu-723a-cut`.

## Blockers/questions
- None.

## Last verification
- Sweep, release, seeds 1-200 at 4096 cases, four runners: fails only mixed 145, 152, 184,
  put-back 103 (cause A) and placement 57, 198 (cause C); 105 cleared, none added.
- `cargo test -p fin-core`, `cargo test -p fin-store --test seen_rev`, clippy `-D warnings`
  on fin-core and `node scripts/gates.mjs` (56 of 56) pass, 2026-11-25.
