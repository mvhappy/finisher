# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check over every fin
output, RPC result and stream element as one key-type map (coordinator, 2026-11-25).

## Status
- Re-checked three times, no blockers. sp4c-edit-breadth (c6c2486e2) merged in at d0961b676:
  #687 P2's trust count is `adoptedTotal`; #731's `agent.session.delete` `gc` is workspace gc's
  answer (`deletedFiles`, `foldersTotal`), `gcError` `{code, message, fix?}`; audit details
  keep their names. Not merged into integration.

## Next step
- Merge into sp4c-edit-breadth; close #571.

## Blockers/questions
- #740: type the OUTPUT_UNTYPED exceptions, untyped list elements and registry_output::Object.
- Base: #743 (fin catalogue_details).

## Last verification
- 2026-11-25 (after the merge): conventions and registry node tests; check-registry; regen
  clean; contracts vitest; finisherd rules, trust, adoption, console, workspace gc and
  tombstones; cargo test fin (FIN_REQUIRE_SERVER=1; base #743 only); clippy fin; tsc
  (finisherd, contracts, preview, fin-node); e2e agent, workspace, claude; gates.
