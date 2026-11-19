# sp7g-b3-batch — Plan 7G Task 3 (`fin batch` over every composable write)

## Goal
Step 0 (Task 2 re-check fixes), then Task 3: batch through `lines.rs`, one tx for the whole input (OD1), derived composable list, `$<kind>N` bindings.

## Status
- [x] Step 0: Task 2 re-check fixes (4486b132)
- [x] Task 3 built and ticked in `TASKS.md`; unit, `cli_batch` (server) and both mutants done
- [ ] `agent-attribution.test.ts` (`argshash_matches_fin_own`) and the full verification set

## Next step
- Coordinator: `crates/fin/src/commands/tests.rs` is 602 lines (cap 600, `check-file-size`), 2 over
  since 0766a228 (its `args_hash_of_4b_inputs_is_unchanged` rewrite grew by 2 lines). Trim 2 lines.
- Then rerun `node scripts/gates.mjs`, `pnpm test:gates`, rebuild `build:test`, `pnpm e2e`, `pnpm sandbox:suite`.

## Blockers/questions
- Not ready for review/merge until the file-size gate passes.

## Last verification
- At 6ffa33c2: `cargo fmt --all --check` pass; clippy `--workspace --all-targets -D warnings` pass;
  `FIN_REQUIRE_SERVER=1 cargo test --workspace --no-fail-fast` 4997 passed, 1 failed (#19 `reaper_linux`
  signals, flaky); `pnpm test` 3605 passed, 1 failed (`agent-codex-probe` needed `pnpm codex:pin`; 22/22
  alone after pinning); `node scripts/gates.mjs` 39/40: `check-file-size` fails as above.
- Not run: `pnpm test:gates`, `pnpm e2e`, `pnpm sandbox:suite`.
