# sp7e2-am0b: Task AM-0 review fixes

## Goal
Fix the review of `8172cfe9`: B-1 (harness.ask matched exactly, no glob), S1 (remember:false
when the command is not exactly rememberable), S2 (bind and denied wiring tests), S3 (bad
autoMode/guardian reads manual, with a warning), N1–N6 and issue notes; then the full Linux set.

## Status
- Integration `665ebd8c` merged.

## Next step
- B-1 test-first.

## Blockers/questions
- None.

## Last verification
- At `8172cfe9`: tsc, fmt, pnpm test (1 known flake #104), gates 40/40, e2e agent/claude/subagents.
