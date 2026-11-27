# sp7h-t10-codex — 7H Task 10: Codex runner (#828, lane l2)

## Goal
`packages/eval/src/harness/codex.ts` (+ test on `fake-codex`): `--cli codex:<model>`, ChatGPT
sign-in only, token budget as the per-session limit.

## Status
- Merged integration with 7E Task 13 (3f5749649); codex tests 11/11.
- Opus review fixed (fake-codex exemption needs the test-hooks build; inherited FIN_CODEX_BIN
  dropped; accountChanged unit tests; duplicate --cli codex message; docs). Rejected: resume
  marker for --codex-bin (same as --claude-path; sign-in checked).

## Next step
- Full eval tests, tsc, regen (no diff), gates; commit; land; tasks done 828; cleanup.

## Blockers/questions
- none (#834 open: eval server knows no Codex model list; named model kept).

## Last verification
- vitest packages/eval 218/218; tsc; pnpm regen (no diff); gates 59/59.
- vitest harness/codex.test.ts on the merged tree: 11 passed.
