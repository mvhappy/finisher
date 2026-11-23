# md1-253-template-check-queue

## Goal
#253: look-started template checks run one at a time per server (look-check-queue.ts), so N
unchecked templates no longer mean N jobs and N stage copies at once; pin the engine's
BLAKE3 dedupe of a gate check and a look check on the same bytes. SVG side untouched.

## Status
- Done, unmerged: look-check-queue.ts, ensure through it; Codex review blocker fixed (a look's
  check holds its slot and staged input until its job ends; input-lost end not backed off).
- Base sp4c-edit-breadth merged in.

## Next step
- Coordinator re-review, then merge into sp4c-edit-breadth.

## Blockers/questions
- A queued engine job has no bound of its own: one never dispatched holds the looks' queue.
- SVG checks (svg-check.ts) can adopt makeLookCheckQueue; owned by another stream.

## Last verification
- vitest: template-check, template-check-deadline, media-look-kind, budgets, asset-place: 99/99.
- New look-wait test and input-lost test fail on 8ad121a7b (red check), pass now.
- tsc -p apps/finisherd: clean. gates: all 50 passed.
