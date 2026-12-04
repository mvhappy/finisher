# e-964-plugin-ui: 8K Task 8 (#964)

## Goal
`plugin.ui` job kind, `ui.render`, state documents and the SDK entry points (plan 8K Task 8).

## Status
- Implemented and verified; As-built paragraph written in plan Task 8.

## Next step
- Parent: review, land.

## Blockers/questions
- RPC answers `documentJson` (text): output conventions refuse an untyped value; owner may prefer an exception.

## Last verification
- Targeted cargo tests, clippy, fmt, vitest (render 11/11, SDK surface, contracts, exports pin), tsc, gates --fast: pass.
