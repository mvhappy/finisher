# sp8c-e19-builders

## Goal
8C Task 19: builders over transcripts (captions from a transcript, caption resync, paper edit)
in fin-core; `caption.setWords` becomes a client op with client checks (Decision 22).

## Status
- Implemented; review (B1, S1-S6, O1) and re-review (1-4, optionals) fixes committed; not merged.

## Next step
- Coordinator: re-review, then merge into sp4c-edit-breadth.
- Task 20: the CLI, the `ARTIFACT_STALE` catalogue row (reasons incl. `wordsChanged`), the
  `INVALID_REQUEST` linked* reasons (`linkedNoRoom`, `linkedEdge`, `linkedSameTrack`, `linkedKind`, `transitionAtCut`), and dropping `COMMAND_LATER` in fin's schema_registry test.

## Blockers/questions
- Owner to confirm S4: cut mode keeps the lead-in before the first word and the tail after
  the last (plan Task 19 Design line).
- Follow-ups O2-O4 and the remapAmbiguous floor: listed in the plan's Task 19 notes.

## Last verification (2026-11-25)
- cargo test -p fin-core: 1496 pass (incl. 3 properties); fin registry/schema tests: 44 pass.
- clippy fin-core and fin (fin-store/test-hooks): clean; fmt clean; 31 hand mutants killed.
- gates: 54 of 55; check-typecheck fails in packages/fin-node exports-pin, whose inputs
  (packages, apps, crates/fin-node) are unchanged from 80e42af28.
