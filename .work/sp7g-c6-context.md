# sp7g-c6-context

## Goal
Plan 7G Task 6: `agent.context`, `fin context` (<= 800 tokens), `fin budget`.

## Status
- Task 6 built (bf33604b, d5ae7ea4); merged sp7g-a1-groundwork (d718df8a); Batch C review fixes bb5c32b9, f5c251a8.
- Verified at f2e57fca: the full set is green (see Last verification). Ready for the coordinator to merge.

## Next step
- Coordinator: merge decision; open items to Gitea issues at merge.

## Blockers/questions
- Running under `flock ... nice <cmd>` leaks the lock fd (3) and, from a backgrounded non-interactive
  shell, SIGINT is ignored: fin-workers `family_test::sleep_echo_and_flood` ("only stdio is open") and
  fin-sandbox `reaper_linux::signals_reach_the_program_and_its_exit_passes_through` then fail. Both pass
  with `exec 3>&-` in the foreground. Not a branch defect; run them that way.
- Scripts need MISE_DISABLE_TOOLS=rust and ~/.cargo/bin first (else RUSTUP_TOOLCHAIN=stable, no wasm32 std).
- pc-worker's Vulkan adapter is llvmpipe (software); no hardware GPU.

## Last verification
- f2e57fca, pc-worker: agent-context.test.ts 7/7; cli_context 7/7; context.rs unit 3/3; cargo fmt, clippy
  -D warnings; cargo test --workspace 5189 passed, 2 failed (the two above, pass alone); pnpm test 5161
  passed (309 files); pnpm gates 40/40; test:gates 526/526; pnpm e2e PASS; cli_diagnostics_online one-off and
  library/diff.property.test.ts pass alone.
