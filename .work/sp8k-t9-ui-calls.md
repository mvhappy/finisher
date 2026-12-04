# sp8k-t9-ui-calls (Gitea #918, plan 8K Task 9)

## Goal
Host calls `ui.state.set`, `ui.notify`, `ui.reveal`; RPCs `plugin.ui.reveal`, `plugin.ui.subscribe` (stream), `plugin.ui.subscribe.update`.

## Status
- Protocol, error codes, render seams, UI service (`apps/finisherd/src/plugins/ui/{budget,subscribe,notices,host-calls,service,calls-rpc}.ts`), contracts and naming: done.
- Tests: `apps/finisherd/test/plugin-ui-calls.test.ts` (27) green.

## Next step
Lane A review; not submitted to the land queue.

## Blockers/questions
None.

## Last verification
vitest plugin-ui-calls + 17 neighbouring files green; tsc clean; check-registries, generated types, error ledger green; cargo test (fin-plugin-api, fin-errors, fin-plugin-test, fin-node) 984 passed.
