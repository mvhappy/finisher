# arch-326-t7-store-authority

## Goal
Arch D55 Task 7 (plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`): `Store` is given its lease authority; creator's wait observes; fallible epoch floor; gate enabled; specs.

## Status
- Code, tests, specs done; review fixes for the epoch floor (link-only 0, unreadable entry type, reason names the dir) done and verified; pushed.

## Next step
- Owner: review and merge into sp4c-edit-breadth; then Task 8 lease half.

## Blockers/questions
- Task 8 lease half (`MemLeaseAuthority`) not on this branch (plan wanted it before 7.3).
- 7.4 NAS run and 7.5 Codex review not done.

## Last verification
- After review fixes: fin-store (test-hooks) 1281 passed 0 failed; fin-store-xhost builds; clippy -D warnings clean; check-test-hooks ok; pnpm gates 57/57.
