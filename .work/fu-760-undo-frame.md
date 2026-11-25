# fu-760-undo-frame

## Goal
#760: the e2e history scenario's step 14 write (seen-rev judged) passes: her own copy
(judge ruling 2026-11-25) moves her frame like her undo; oracle proof.

## Status
- Rule built (fin-core `own_frames` + `Window::own_copies`, store `own_copy`, wasm none).
- Oracle cases_760, mixed_with own copies in all four runners, store seen_history green.
- Specs D41 and sp4 §4.3 updated.

## Next step
- Finish the release sweep (seeds 1-300 x 4096), re-measure floors in seen_rev_props.
- Targeted verification list, clippy, fmt, gates; e2e history scenario.

## Blockers/questions
- None.

## Last verification
- fin-core seen_rev_props (debug, test-hooks): 106 passed. fin-store seen_history: 5 passed;
  lib own_copy: passed.
