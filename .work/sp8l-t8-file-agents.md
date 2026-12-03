# sp8l-t8-file-agents (#941, 8L Task 8)

## Goal
File commands for agents, mode policy (`plugin.file` needs `draft`/`auto`), M2 scrubbing, and `plugin.file` v1 diagnostics journal entries (Decision 8); stacked on `sp8l-t7-file-rpc`.

## Status
- Ready for review on `sp8l-t8-file-agents`.
- Open items: none for Task 8; publish direction (`plugin.file` publish receipt scrubbing) remains Task 10.

## Next step
- Code review and landing after `sp8l-t7-file-rpc` lands.

## Blockers
- Depends on `sp8l-t7-file-rpc` (#940) landing first.

## Last verification
- `cargo fmt` clean.
- `cargo test -p fin-core --test all events`: 120 passed, 0 failed.
- `cargo clippy -p fin-core --all-targets -- -D warnings`: pass (0 warnings).
- `pnpm regen`: fixpoint clean.
- `node scripts/check-typecheck.mjs`: pass across workspace.
- `node scripts/check-test-binaries.mjs`: pass.
- `pnpm vitest run --maxWorkers=4` (13 files: `agent-file-commands`, `agent-command-of`, `agent-rules-plugin-egress*`, `plugin-file-*`, `plugins-diagnostics`, `agent-jobs-modes`): 13 files passed, 220 tests passed, 0 failed.
