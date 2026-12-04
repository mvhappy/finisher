# e-964-plugin-ui: 8K Task 8 (#964)

## Goal
`plugin.ui` job kind, `ui.render`, state documents and the SDK entry points (plan 8K Task 8).

## Status
- Rust done: protocol/ui.rs, fin-node plugin_ui.rs (+napi), UI_STATE_INVALID/UI_SURFACE_UNKNOWN, Rust SDK surface, fin-core plugin.ui row.
- Tests written: TS SDK surface.test.ts, finisherd plugin-ui-render.test.ts (both failing: no impl yet).

## Next step
- TS SDK surface.ts + runtime; finisherd kind, ui/state.ts, ui/render.ts, rpc, egress surfaceJob; contracts; regen.
- As-built paragraph in plan Task 8; clippy/fmt/tsc/gates --fast.

## Blockers/questions
- none

## Last verification
- cargo test fin-node --test plugin_ui (4 ok), fin-plugin-sdk --test surface (ok), fin-core --test all events_ (90 ok).
