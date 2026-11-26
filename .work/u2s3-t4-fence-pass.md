# u2s3-t4-fence-pass

## Goal
U2 stage 3 Task 4: the shared fence pass (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`).

## Status
- Implemented; review findings fixed; the per-branch ruling (2026-11-26) on unreadable held records applied in code, tests, spec §4.9.3 and the plan's built notes. Final-review findings B1 (post-write claim re-check of the mends and step 5's release), O1 (step 5 waits for a mend under way) and O2 (a lease's own check mends its record) fixed with tests. Pushed to `home`, not merged.

## Next step
- Re-review, then merge into `sp4c-edit-breadth`.

## Blockers/questions
- None.

## Last verification
- Targeted fin-store suites (14), `--lib lease::`, the 3 new tests 20x, clippy (both feature sets), check of xhost/fin-node/fin, `pnpm gates`.
