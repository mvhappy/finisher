# arch-326-t7-store-authority

## Goal
Arch D55 Task 7 (plan `docs/superpowers/plans/2026-11-23-arch-store-seam.md`): `Store` is given its lease authority; creator's wait observes; fallible epoch floor; gate enabled; specs.

## Status
- Code, tests, specs done and verified; pushed.

## Next step
- Owner: review and merge into sp4c-edit-breadth; then Task 8 lease half.

## Blockers/questions
- Task 8 lease half (`MemLeaseAuthority`) not on this branch (plan wanted it before 7.3).
- 7.4 NAS run and 7.5 Codex review not done.

## Last verification
- fin-store (test-hooks) all green; fin-store-xhost builds; clippy -D warnings clean; check-test-hooks ok.
- fin cli_online (FIN_REQUIRE_SERVER=1): project_create*, project_status_prints_json (takeover), read_only_commit_exits_4 ok; pnpm gates 57/57.
