# sp8c-e19-builders

## Goal
8C Task 19: builders over transcripts (captions from a transcript, caption resync, paper edit)
in fin-core; `caption.setWords` becomes a client op with client checks (Decision 22).

## Status
- Implemented, tested and committed on this branch; not merged.

## Next step
- Coordinator: review, then merge into sp4c-edit-breadth.
- Task 20: the CLI, the `ARTIFACT_STALE` catalogue row, and dropping `COMMAND_LATER` from
  fin's `every_client_op_is_named_by_a_row` once `fin caption resync` names the op.

## Blockers/questions
- None.

## Last verification (2026-11-25)
- cargo test -p fin-core: pass; fin schema/registry tests: pass.
- clippy fin-core (all targets) and fin (all targets, fin-store/test-hooks): clean; fmt: clean.
- pnpm regen: no generated change.
- gates: 54 of 55 pass; check-typecheck fails in packages/fin-node exports-pin (no TS or
  fin-node file changed on this branch; not checked at the base).
