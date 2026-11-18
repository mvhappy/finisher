# sp6b2-a-spikewin

## Goal
6B-2 Task 4: D3D11VA VP9/AV1 hardware spike on the Windows GPU bench; record in TASKS.md.

## Status
Done: go. All VP9 vectors and AV1 clips bit-exact on both GPUs, also in the worker AppContainer.
Record committed in TASKS.md under Task 4 (ticked).

## Next step
Coordinator: apply the proposed revision-5 refinements (TASKS.md Task 4 record) to the plan,
then merge this branch into sp6b2-a.

## Blockers/questions
None.

## Last verification
2026-11-18: spike runs on the bench (elevated, non-elevated, confined; dGPU and iGPU).
