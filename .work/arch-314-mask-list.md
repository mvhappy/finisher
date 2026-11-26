# arch-314-mask-list

## Goal
Vocabularies plan Task 6 (arch D47, #314): a list of masks per item (model, ops, params,
footprints, eval), `fin mask add|update|move|drop|ls`, additive model step 11 -> 12.
Do not merge before Task 7 (compositors, stacked branch).

## Status
- Built: model, ops, params, footprints, eval (Layer.masks, per-instance mattes), step files,
  fin mask commands, spec notes (6.4). Tests 6.1 written and green.

## Next step
- Owner decision on the eval corpus coverage gate (below), then Task 7 stacks on this branch.
- At merge time: re-pin third_party/skew-client.json to integration's last schema-11 commit.

## Blockers/questions
- `eval_corpus::corpus_covers_the_plan` wants bezier keys on the new animatable
  `masks.<id>.*` paths: needs a new corpus case (the corpus was to stay unchanged). Asked.
- fin server tests not run here (no fin-node build).

## Last verification
- cargo test -p fin-core: all green but corpus_covers_the_plan.
- cargo test -p fin-store: green. cargo test -p fin --bin fin: green but
  every_composable_command_round_trips (transcript.cut, pre-existing on base, #794).
