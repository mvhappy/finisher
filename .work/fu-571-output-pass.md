# fu-571-output-pass

## Goal
#571 owner decision (2026-11-24): one pre-release breaking pass over fin's and the RPCs' output
shapes (items 1, 3, 4, 5, 7, 18–31) with the output conventions as a check over every fin
output, RPC result and stream element as one key-type map (coordinator, 2026-11-25).

## Status
- Second re-check fixed (2026-11-25): e2e scripts read the new names; OUTPUT_UNTYPED with
  scoped exceptions (#740); open keys scoped by sibling keys; stale `at` fails in the contracts
  test; stored job errors keep null details. sp4c-edit-breadth merged in at caac574f4. Not merged.

## Next step
- Re-check review; merge; close #571.

## Blockers/questions
- #740: type the OUTPUT_UNTYPED exceptions, untyped list elements and registry_output::Object.
- Base: clippy of fin-store without test-hooks warns on unused `path` (lease/record.rs:131).

## Last verification
- 2026-11-25: gates; node tests of the conventions and registry; contracts and jobs vitest;
  cargo test fin-jobs, fin (FIN_REQUIRE_SERVER=1; base #743 only); tsc; e2e every scenario
  passes but library (worker1 Landlock probe, #644/#718).
