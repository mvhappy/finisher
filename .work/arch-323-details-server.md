# arch-323-details-server (D51 Task 4e, #323)

## Goal
Typed, closed `details` for the `server`, `auth`, `devices`, `library` and `review` codes
(plan `docs/superpowers/plans/2026-11-23-arch-errors.md`, Tasks 4a–4e).

## Status
- server, auth, review typed (58 of 67).
- devices typed (11 of 21), library typed (35 of 48); Open reasons beside their rows.

## Next step
- Strict runs (`FIN_STRICT_ERRORS=1`) over the group's server and `fin` tests.
- Plan line `4e` (As built), final commit.

## Blockers / questions
- None.

## Last verification
- `cargo test -p fin-errors`, `cargo test -p fin --test catalogue_details` (skip server), `pnpm -r typecheck`: green.
