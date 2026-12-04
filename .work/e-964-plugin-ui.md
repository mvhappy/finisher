# e-964-plugin-ui: 8K Task 8 (#964)

## Goal
`plugin.ui` job kind, `ui.render`, state documents and the SDK entry points (plan 8K Task 8).

## Status
- Rust done: protocol/ui.rs, fin-node plugin_ui.rs (+napi), UI_STATE_INVALID/UI_SURFACE_UNKNOWN, Rust SDK surface, fin-core plugin.ui row.
- TS SDK surface.ts + runtime; finisherd kind, ui/state.ts, ui/render.ts, plugin.ui.render RPC, egress surfaceJob, regen: done.

## Next step
- Neighbouring targeted tests (contracts rpc-results, command-of, egress, jobhost_params, sdk index), clippy/fmt/gates --fast.
- As-built paragraph in plan Task 8; clippy/fmt/tsc/gates --fast.

## Blockers/questions
- none

## Last verification
- cargo test fin-node --test plugin_ui (4 ok), fin-plugin-sdk --test surface (ok), fin-core --test all events_ (90 ok).
- vitest plugin-ui-render.test.ts 11/11, plugin-sdk surface.test.ts 1/1; finisherd tsc clean.
