# sp7g-c7-note

## Goal
Plan 7G Task 7 (Decision 17): `fin note <text>|-` and the `note` node (`agent.note`, session principals only).

## Status
- Tests written first (agent-note.test.ts, cli_note.rs); implementation in place, not yet verified.
- Built on sp7g-c6-context (0eddc503) + home/sp4c-edit-breadth.

## Next step
- Build fin-node (+ build:test), run the note tests, fix, regenerate registry.json, full set, commit `feat(agent): fin note`.

## Blockers/questions
- Idle with no run at all: `nodes.runId` is NOT NULL (a run-less node needs a migration, which Decision 20
  leaves to the placements), so a note goes to the latest run; a session with no run yet gets
  `INVALID_REQUEST {reason: noRun}`.
- No per-node journal path exists (journal-content.ts has none), so nothing was added there.

## Mutants (killed by)
- pending

## Last verification
- none yet
