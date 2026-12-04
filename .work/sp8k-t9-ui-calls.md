# sp8k-t9-ui-calls (Gitea #918, plan 8K Task 9)

## Goal
Host calls `ui.state.set`, `ui.notify`, `ui.reveal`; RPCs `plugin.ui.reveal`, `plugin.ui.subscribe` (stream), `plugin.ui.subscribe.update`.

## Status
- Rust protocol (`protocol/ui_calls.rs`), `call:` ids, `UI_RATE_LIMITED`, `pluginUiMissingIds`: done, generated.
- finisherd: tests and implementation next.

## Next step
Write `apps/finisherd/test/plugin-ui-calls.test.ts` (failing), then `plugins/ui/{calls,notify,reveal,subscribe,budget}.ts`.

## Blockers/questions
None.

## Last verification
cargo test -p fin-plugin-api -p fin-errors -p fin-plugin-test: green; fin-node plugin_ui: green.
