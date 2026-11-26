# arch-314-mask-list

## Goal
Vocabularies plan Task 6 (arch D47, #314): a list of masks per item (model, ops, params,
footprints, eval), `fin mask add|update|move|drop|ls`, additive model step 11 -> 12.
Do not merge before Task 7 (compositors, stacked branch).

## Status
- Failing tests written: tests/ops_mask_list.rs, tests/eval_frame_masks.rs (red: unknown op
  `mask.add`, `masks` ignored by eval).

## Next step
- Model (`model/mask.rs`), ids (`mk`), ops, params, eval, then step files and `fin mask`.

## Blockers/questions
- none

## Last verification
- cargo test -p fin-core --test ops_mask_list --test eval_frame_masks: red, as intended.
