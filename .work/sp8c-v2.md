# sp8c-v2

## Goal
Land 8C Tasks 7, 10 and 13 (on top of Batch A, 14, 15a) on integration `sp4c-edit-breadth`.

## Status
- Tasks 7 and 13 (with review fixes) merged; Task 10 (`sp8c-t10`, fixes `ca1b1a38`) waits on its re-check.
- Full set on `0a5fd831` failed on `index.d.ts` (602 lines) and the missing `fin-fetch` CI test line: both fixed here.
- Task 13 fix round (`e916abb2`) merged before a re-check; re-check of Tasks 10 and 13 running.

## Next step
- Re-check verdicts; fix what they find; merge `sp8c-t10`; merge integration; full set; fast-forward integration.

## Blockers/questions
- None.

## Last verification
- `check-ci-tests`, `check-file-size`: pass (2026-11-18).
