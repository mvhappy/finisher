# sp7g-c6-context

## Goal
Plan 7G Task 6: `agent.context`, `fin context` (<= 800 tokens), `fin budget`.

## Status
- Task 6 built (bf33604b, d5ae7ea4); merged sp7g-a1-groundwork (d718df8a).
- Batch C review fixes in progress: 800-token measure (newline, rounded up), a person's tries
  newest first by number, lapsed cards not counted, `left` tested, `budgetOf` comment, a
  session's `--branch` refused with USAGE.

## Next step
- Full set in this branch's own target dir under the full-set lock; rerun alone the earlier
  one-offs (gates' wasm32 builds, `fire_and_forget_runs_leave_no_unhandled_error_in_the_server_log`,
  `library/diff.property.test.ts`).

## Blockers/questions
- gates' wasm32 builds failed twice with "can't find crate for core/std" inside `pnpm gates`
  while the same commands pass when run alone; cause not found yet.

## Last verification
- Before the review: agent-context.test.ts 5/5, cli_context.rs 7/7, fmt, clippy, tsc.
