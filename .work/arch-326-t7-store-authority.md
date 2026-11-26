# arch-326-t7-store-authority

## Goal
Arch D55 Task 7 (plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`): `Store` is given its lease authority; creator's wait observes; fallible epoch floor; gate enabled; specs.

## Status
- Code, tests, specs done; `cargo test -p fin-store --features test-hooks` green.

## Next step
- `fin` online tests for create/takeover paths; `pnpm gates`; push.

## Blockers/questions
- Task 8 lease half (`MemLeaseAuthority`) not on this branch (plan wanted it before 7.3).
- 7.4 NAS run and 7.5 Codex review not done.

## Last verification
- fin-store (test-hooks) all green; fin-store-xhost builds; clippy -D warnings clean; check-test-hooks ok.
