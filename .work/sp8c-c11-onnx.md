# sp8c-c11-onnx — 8C Task 11: ONNX sessions and the SDK's `onnx` feature (#684)

## Goal
Plan `docs/superpowers/plans/2026-11-15-sub-project-8c-analysis-speech.md` Task 11: SDK `onnx`
feature (`Onnx::init_from`, `Session` with A1 settings, version refusal), `fin-analyze` crate with
`onnx_sessions`, the listed tests; land into `sp4c-edit-breadth`.

## Status
- Branch from integration 846823a63 (Gitea down at start; work local).
- Design questions sent to a judge (API shape, exact-version check, A1 fixture scope, lib target).

## Next step
- Failing tests, implement, checks, review, As-built note, land.

## Blockers/questions
- Gitea unreachable (home DNS); crates proxy answers 502, so cargo runs `--offline`.

## Last verification
- none yet
