# sp7g-c6-context

## Goal
Plan 7G Task 6: `agent.context`, `fin context` (<= 800 tokens), `fin budget`.

## Status
- Task 6 built (bf33604b, d5ae7ea4); merged sp7g-a1-groundwork (d718df8a); Batch C review fixes bb5c32b9, f5c251a8.
- Verified at f2e57fca: the full set is green except `pnpm sandbox:suite` (see Next step).
- Re-check fix: held budget card test, handoff and comment nits.

## Next step
- `pnpm sandbox:suite` (part of the owner's full set) has not been run on this branch: run it on a free
  worker, under the heavy-command lock (`flock -o`).
- Coordinator: merge decision; open items to Gitea issues at merge.

## Blockers/questions
- None.

## Last verification
- f2e57fca: agent-context.test.ts 7/7; cli_context 7/7; context.rs unit 3/3; cargo fmt, clippy
  -D warnings; cargo test --workspace 5189 passed, 2 failed (flaky `reaper_linux` signals under a
  backgrounded shell, and `family_test::sleep_echo_and_flood` without `flock -o`; both pass alone);
  pnpm test 5161 passed (309 files); pnpm gates 40/40; test:gates 526/526; pnpm e2e PASS.
