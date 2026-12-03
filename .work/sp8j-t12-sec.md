# sp8j-t12-sec (#886, #889: 8J Tasks 12 and 15, land branch)

## Goal
- Task 12 (#886): sessions record role and saved-prompt id and hash; a session's role is pinned at start (agent 0025 `roleSnapshot`), fails closed when its pack is gone, and resume reports `roleChanged` with `pinned`.
- Task 15 (#889): `content` conformance profile in `fin-plugin-test`, `examples/plugins/agent-content/`, fork scenario.

## Status
- Merged with sp4c-edit-breadth; Opus and Codex re-check findings fixed.

## Next step
- Land (full `pnpm gates` on the land runner).

## Last verification
- `cargo test -p fin-plugin-test --lib` and `--tests`, clippy `-D warnings`, `cargo fmt --all --check`, typecheck, 31 targeted vitest files (520 tests), `fork-cases.test.mjs` (8), `pnpm regen` (no diff), `check:crate-age` pass. `pnpm gates` not run here.
