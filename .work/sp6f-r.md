# sp6f-r

## Goal
Land 6F Batches A–B, Tasks 10, 12, 19, 20 and the sp6f-int fin-audio reconciliation on integration (Gitea #148).

## Status
- `sp6f-r` is `sp6f` with the old `wip` subject reworded (identical tree) plus the Task 19 reconcile.
- Tasks 5, 11 and 12 (rounds 3–4) merged after fresh Opus reviews (all approved); integration merged in.
- Opus review of the integration merge: `media.svgVerdict` never opens a link/FIFO/device; failures only the bytes' own; contract doc updated.
- `harness_off_by_default`: no code fault; 7/7 on this branch; the earlier failure was a timeout at load 200+ (#22).

## Next step
- Full set on this head (VM, one slot), then fast-forward integration.

## Blockers/questions
- None.

## Last verification
- Per-task checks in each merged branch's commits; `check-file-size`, `check-ci-tests` on this head pass.
- Review fixes: finisherd typecheck; vitest svg-verdict (3x 17/17), media-svg-check + template-check* + asset-probe (75/75); fmt, file-size, commit messages, core-types generate (no diff).
