# arch-342-rules-no-reopen

- Goal: #342, command rules resolve `where` only for rules that can decide the call; no engine reopen for `project.list`.
- Status: done; landing.
- Next step: land.
- Blockers/questions: none. Accepted residual: closed project with a manifest over 64 KiB sizes as unknown (fail closed, as rootsOf).
- Last verification (2026-11-20): cargo test --workspace --no-fail-fast (only fin-workers sleep_echo_and_flood, #348 flake); clippy -D warnings ok; pnpm test 5605 pass, 3 load flakes pass on rerun; gates 42/42; pnpm e2e ok; after merging integration: affected tests 109/109, gates 42/42.
