# sp8k-t3-spaces-handles (plan 8K Task 3, #913)

## Goal
Coordinate spaces, gestures and options, `ui.handles`, `ui.tools`, overlay mappings and mark
shapes (fin-plugin-api `manifest/ui/{spaces,marks,handles,tools,overlays}.rs`,
`validate/ui/{bindings,gestures,overlays}.rs`), errors `UI_SPACE_UNKNOWN`,
`UI_TOOL_GESTURE_UNSUPPORTED` (`fin-errors` `codes/plugins/ui.rs`), `x-ui` v2 and its mirror.

## Status
- Implemented and green; awaiting review.

## Next step
- Opus review via delegate_task; fix findings; merge home/sp4c-edit-breadth if moved.

## Blockers/questions
- None.

## Last verification
- `cargo test -p fin-plugin-api -p fin-errors` 308 pass; clippy both `-D warnings` clean; fmt clean.
- `pnpm regen` fixpoint; ui-tables node test 2/2; contracts vitest 23/23, tsc clean; gates --fast 32/32.
