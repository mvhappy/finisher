# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Step 0 (Task 2 re-check fixes), then Task 3: batch through `lines.rs`, one tx for the whole input (OD1), derived composable list, `$<kind>N` bindings.

## Status
- [x] Step 0: Task 2 re-check fixes (4486b132)
- [x] Task 3 built and ticked in `TASKS.md`; unit, `cli_batch` (server) and both mutants done
- [x] Full verification set green at d4e67165. Ready for review/merge.

## Next step
- Coordinator: review and merge; open items to Gitea issues at merge.

## Blockers/questions
- None.

## Last verification
- d4e67165: `cargo fmt --all --check`; clippy `--workspace --all-targets -D warnings`; `cargo test -p fin --bin fin` 197/197.
- `FIN_REQUIRE_SERVER=1 cargo test --workspace --no-fail-fast` (at 6ffa33c2) 4997 passed, 1 failed: #19 `reaper_linux` signals (flaky, allowed).
- `pnpm test` (at 6ffa33c2) 3605 passed, 1 failed: `agent-codex-probe` needed `pnpm codex:pin`; 22/22 alone after pinning.
- `node scripts/gates.mjs` 40/40; `pnpm test:gates` pass; `pnpm e2e` pass; `pnpm sandbox:suite` pass (8 suites ok; namespace cases skip on a host without unprivileged user namespaces).
