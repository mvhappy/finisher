# arch-323-details-server (D51 Task 4e, #323)

## Goal
Typed, closed `details` for the `server`, `auth`, `devices`, `library` and `review` codes
(plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Tasks 4a–4e).

## Status
- 104 of 136 typed; 32 Open with reasons beside their rows; plan line 4e written.
- Strict runs not done: host overloaded; lane rule is one cargo job at a time (vitest's
  global setup builds fin-node `build:test`, so it counts).

## Next step
- When `uptime` load < 16 and no other lane cargo runs: `CARGO_BUILD_JOBS=4`, then
  `FIN_STRICT_ERRORS=1` vitest batches of 6 (one at a time) over the group's server tests,
  `FIN_STRICT_ERRORS=1 FIN_REQUIRE_SERVER=1 cargo test -p fin --test <cli tests>`.
- Clippy on fin-errors and fin-core; `pnpm regen` no-diff; `check-generated-types`.

## Blockers / questions
- None (waiting on the host).

## Last verification
- `cargo test -p fin-errors`, fin-core `--test events`, fin `--test catalogue_details`
  (skip server), `pnpm -r typecheck`, check-{file-size,commit-messages,error-ledger,rust-fmt}: green.
