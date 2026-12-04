# fu-228-win-e

- Goal: fix the remaining Windows CI reds of #228 (run 47244873273, job 144745464733; Rust + Vitest), excluding the cliHome guard (fu-228-win-root) and fu-228-win-d items. Not security work.
- Status: Neon child's draft committed UNVERIFIED (its turn ended while a `heavy` run was queued): fin-store compact_cleanup.rs; path-files.ts; tests customise-rpc, agent-claude-detect, plugins-review, agent-child-resume, agent-rpc, project-list.
- Next step: run `cargo test -p fin-store --test compact_cleanup` and `-p fin-errors --test raised`, then vitest on the six test files (CARGO_TARGET_DIR=~/.cache/fin-targets/lane-b-228e, already handed off), clippy and `pnpm gates`; then independent review (Codex gpt-6.2-sol high), Neon fix rounds 1-2, then Opus; log rounds on #228; then land submit --lane b --task 228.
- Blockers: none.
- Last verification: none on this draft.
