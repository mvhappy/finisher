# sp8k-t3-spaces-handles (plan 8K Task 3, #913)

## Goal
Coordinate spaces, gestures and options, `ui.handles`, `ui.tools`, overlay mappings and mark
shapes (fin-plugin-api `manifest/ui/{spaces,marks,handles,tools,overlays}.rs`,
`validate/ui/{bindings,gestures,overlays}.rs`), errors `UI_SPACE_UNKNOWN`,
`UI_TOOL_GESTURE_UNSUPPORTED` (`fin-errors` `codes/plugins/ui.rs`), `x-ui` v2 and its mirror.

## Status
- Review round 1 fixed (findings 1–4, optional 1, 3, 4); one optional rejected (commit).
- Presubmit fixes: six detail keys added to `DETAIL_KEYS` (now split `names_details.rs` A–L / `names_details_mz.rs` M–Z for the size limit); manifest `Handle` schema renamed `UiHandle` (clashed with the protocol `Handle`); regenerated.

## Next step
- Lane lands the branch.

## Blockers/questions
- None.

## Last verification
- `catalogue_details` 8/8, `fin-jobs --test envelope` 9/9, `fin-core --lib` 83, `-p fin-plugin-api -p fin-errors` pass; clippy `-D warnings` and fmt clean; `pnpm regen` fixpoint; gates --fast 33/33.
