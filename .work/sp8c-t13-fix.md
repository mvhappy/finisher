# sp8c-t13-fix

## Goal
Fix the fresh review of 8C Task 13 (model manager) on top of `sp8c-t13-v2`, merged with `sp8c-v2`.

## Status
All review items fixed; deferred items filed as Gitea issues #11-#16. Ready for the coordinator's merge.

## Next step
Coordinator: review and merge into `sp8c-v2`.

## Blockers/questions
None. Model downloads ship direct-only (owner, 2026-11-18); proxy support is Gitea #17.

## Last verification
cargo test (fin-fetch, fin-fonts, fin-node, fin-plugin-api, fin-core, fin): 1892 passed, 0 failed.
clippy -D warnings (all targets; and fin-node/fin-fetch with test-hooks): clean. cargo fmt --check: clean.
vitest analysis-models + contracts: 93 passed. check-typecheck, check-file-size, check-commit-messages: pass.
