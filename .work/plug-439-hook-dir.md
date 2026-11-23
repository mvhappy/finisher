# plug-439-hook-dir

- Goal: #439 leak 1: HookProject.dir never reaches a plugin.hook job; command hooks keep it (plan Task 15; owner decision 2026-11-23).
- Status: implemented test-first (subagent; finished and checked by the stream); Codex review and gates running.
- Next step: act on review; land; then Task 16 (leak 2).
- Blockers/questions: owner questions #511 (hook payload paths) and on #439 (.. relative paths, Task 16).
- Last verification: cargo test + clippy fin-plugin-api, fin-plugin-sdk, fin-plugin-test ok; plugin-sdk 82 ok; finisherd typecheck ok; hook vitest (root) 120 ok; file-size, generated types, sdk-surface ok.
