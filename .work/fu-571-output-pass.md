# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check over every fin
output, RPC result and stream element as one key-type map (coordinator, 2026-11-25).

## Status
- Re-check fixes verified (2026-11-25); sp4c-edit-breadth merged in at 3b15e6c7d. Not merged.
- Storage audit done: every stored type keeps its names and values; renames only on the wire.
  Old stored rows tested: events/state.json consent, job results, review and comment rows.

## Next step
- Re-check review; merge; close #571.

## Blockers/questions
- #740: type fin's registry_output::Object values and untyped list elements.

## Last verification
- 2026-11-25: gates 56/56; cargo tests of changed crates and fin (FIN_REQUIRE_SERVER=1) pass
  except base #743; targeted finisherd vitest and tsc pass; regen clean.
