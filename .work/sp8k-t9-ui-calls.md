# sp8k-t9-ui-calls (Gitea #918, plan 8K Task 9)

## Goal
Host calls `ui.state.set`, `ui.notify`, `ui.reveal`; RPCs `plugin.ui.reveal`, `plugin.ui.subscribe` (stream), `plugin.ui.subscribe.update`.

## Status
- Implemented; lane a review findings O1-O12 and the reveal-name hardening fixed, each with a test; owner calls O3, O4, O11 in the plan's Task 9 "As built" note.
- Tests: `apps/finisherd/test/plugin-ui-calls.test.ts` (36) green.

## Next step
Lane a's re-review; not submitted to the land queue.

## Blockers/questions
None.

## Last verification
pnpm gates: 65 of 66 green, check-rust-fmt cached green at this state (cargo fmt --check clean).
vitest plugin-ui-calls (36) green; of 41 neighbouring files 39 green, 1 skipped; media-refresh-after fails only for a missing make_fixture binary under the checkout's target dir; cargo test (fin-plugin-api, fin-errors, fin-plugin-test, fin-node) 984 passed; tsc, check-registries, check-generated-types, check-error-ledger green.
