# sp7g-c6-context

## Goal
Plan 7G Task 6: `agent.context`, `fin context` (<= 800 tokens), `fin budget`.

## Status
- Task 6 built (bf33604b, d5ae7ea4); merged sp7g-a1-groundwork (d718df8a).
- Batch C review fixes committed (bb5c32b9, f5c251a8); their vitest/cli_context runs pending.

## Next step
- Full set in this branch's own target dir under the full-set lock; rerun alone the earlier
  one-offs (gates' wasm32 builds, `fire_and_forget_runs_leave_no_unhandled_error_in_the_server_log`,
  `library/diff.property.test.ts`).

## Blockers/questions
- gates' wasm32 failures: a plain zsh's mise shims (rtk, pnpm) set RUSTUP_TOOLCHAIN=stable
  (global `rust = "stable"`, no wasm32 std). Scripts now run with MISE_DISABLE_TOOLS=rust and
  ~/.cargo/bin first; other sessions' builds show the same variable.

## Last verification
- Before the review: agent-context.test.ts 5/5, cli_context.rs 7/7, fmt, clippy, tsc.
