# u2s3-t4-fence-pass

## Goal
U2 stage 3 Task 4: the shared fence pass (plan `docs/superpowers/plans/2026-11-26-u2-stage3-branch-leases.md`).

## Status
- Implemented; review findings fixed (B1 let-go entry fails no beat + own torn release mended; B2 pass outliving a failed beat not trusted; let-go eviction cleared; `let_go_not_ours` counter; fresh `check` passes its own entry only). Pushed to `home`, not merged.

## Next step
- Re-review, then merge into `sp4c-edit-breadth`.

## Blockers/questions
- Spec judgement pending: should an unreadable *held* branch record fail the beat (built: yes)? Noted in the plan's Task 4 built notes.

## Last verification
- Targeted fin-store suites, `--lib lease::`, new tests 20x, clippy (both feature sets), check of xhost/fin-node/fin, `pnpm gates`.
