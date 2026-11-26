# arch-314-mask-list

## Goal
Vocabularies plan Task 6 (arch D47, #314): a list of masks per item (model, ops, params,
footprints, eval), `fin mask add|update|move|drop|ls`, additive model step 11 -> 12.
Do not merge before Task 7 (compositors, stacked branch).

## Status
- Built and verified: model, ops, params, footprints, eval, step files, fin mask commands,
  spec notes (6.4), corpus case 25-mask-list (coordinator: option 1).

## Next step
- Task 7 stacks on this branch.
- At merge time: re-pin third_party/skew-client.json to integration's last schema-11 commit.

## Blockers/questions
- none (pre-existing paper-edit failures tracked in #794, not this branch's)

## Last verification
- cargo test -p fin-core (eval_corpus, mask tests, props): green.
- cargo test -p fin with fin-node built: green except #794 (every_composable_command_round_trips,
  cli_apply_paper x2; paper edit, untouched here). cli_output_schema, cli_seen, rpc_contract green.
- pnpm gates: all 57 passed.
