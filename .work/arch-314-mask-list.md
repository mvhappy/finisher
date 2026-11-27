# arch-314-mask-list

## Goal
Vocabularies plan Task 6 (arch D47, #314): a list of masks per item (model, ops, params,
footprints, eval), `fin mask add|update|move|drop|ls`, additive model step 11 -> 12.
Do not merge before Task 7 (compositors, stacked branch).

## Status
- Built and verified: model, ops, params, footprints, eval, step files, fin mask commands,
  spec notes (6.4), corpus case 25-mask-list (coordinator: option 1).
- Review fixes in: MASK_CYCLE/MASK_SOURCE_IN_USE catalogued (typed, validation); range
  references and the look manifest reach hidden matte tracks' items; optional tests added;
  both codes' details take opIndex (re-check finding). Re-check otherwise OK.
- Integration merged in (2026-11-27).

## Next step
- Task 7 stacks on this branch.
- At merge time: re-pin third_party/skew-client.json to integration's last schema-11 commit.

## Blockers/questions
- none (pre-existing paper-edit failures tracked in #794, not this branch's)

## Last verification
- After the integration merge (2026-11-27): cargo test -p fin-errors; fin-core --lib,
  ops_mask_list, mask_list_skew, eval_frame_masks, eval_corpus, eval_range; fin-node
  media_inputs: green. clippy -p fin-core -p fin-errors -p fin-node --all-targets: clean.
- Earlier: cargo test -p fin green except #794 (paper edit, untouched here).
- node scripts/gates.mjs: all 57 passed.
