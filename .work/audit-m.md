# audit-m: Batch M, agent rule hygiene

## Goal
- AGENT-5: file-tool path rules matched on the normalised path (spec agent §7.4 "User path rules").
- AGENT-6: a spawned child keeps to its parent's harness/provider unless a person starts it.

## Status
- AGENT-5 and AGENT-6 done, pushed; waiting on the coordinator's review and landing.

## Next step
- Coordinator review; address findings.

## Blockers/questions
- macOS and Windows case folding tested only over test/support/virtual-fs.ts, not natively.

## Last verification (2026-11-18, on f706f50e; integration still at 814c598f)
- fin-node build, build:test: ok.
- FIN_REQUIRE_SERVER=1 cargo test --workspace --no-fail-fast: 5174 passed, 0 failed, 5 ignored.
- cargo clippy --workspace --all-targets -D warnings: clean.
- FIN_REQUIRE_SERVER=1 pnpm test --maxWorkers=4: 310 files, 5169 passed, 1 expected fail, 30 skipped, 1 todo.
- node scripts/gates.mjs: 40/40.
- pnpm e2e: exit 0, 20 scenarios; GPU steps skipped (no adapter).
