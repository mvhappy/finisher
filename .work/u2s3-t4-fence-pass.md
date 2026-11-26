# u2s3-t4-fence-pass

## Goal
U2 stage 3 Task 4: the shared fence pass (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`).

## Status
- Implemented; review findings fixed; the per-branch ruling (2026-11-26) on unreadable held records applied in code, tests, spec §4.9.3 and the plan's built notes. Pushed to `home`, not merged.

## Next step
- Re-review, then merge into `sp4c-edit-breadth`.

## Blockers/questions
- None.

## Last verification
- Targeted fin-store suites (14), `--lib lease::`, `lease_fence_pass` 20x, clippy (both feature sets), check of xhost/fin-node/fin, `pnpm gates`.
