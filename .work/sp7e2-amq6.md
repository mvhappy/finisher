# sp7e2-amq6 — Task AM-Q6 (plan 2026-11-18-sub-project-7e-auto-modes §4)

## Goal
Refuse human-only calls and `auth.ticket` to a human principal whose connection's peer process
descends from a live session's CLI process (`HUMAN_ONLY {reason: agentProcess}`).

## Status
- Implemented and committed; red then green seen for every new test.

## Next step
- Mutant runs; full verification (fmt, clippy, cargo test fin-node, tsc, pnpm test, gates).

## Blockers/questions
- `chain/chain.ts` (the authorize call site) is outside the plan's file list; no other lane
  owns it. Reported as a deviation. The lineage is wired in `handlers.ts` (`main.ts` is at 599).
- Spec §7.3 paragraph waits for AM-0's docs (plan §8 phase 2).

## Last verification
- the four new/changed vitest files: 55 passed; fin-node `--test peer`: 5 passed
