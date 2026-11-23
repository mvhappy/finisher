# plug-439-hook-dir

- Goal: #439 leak 1: HookProject.dir never reaches a plugin.hook job; command hooks keep it (plan Task 15; owner decision 2026-11-23).
- Status: implemented test-first (subagent; finished and checked by the stream); Codex review and gates running.
- Next step: act on review; land; then Task 16 (leak 2).
- Blockers/questions: owner questions #511 (hook payload paths) and on #439 (.. relative paths, Task 16).
- Last verification: after re-merge: cargo test + clippy (3 crates) ok; plugin-sdk 83 + tsc ok; finisherd typecheck ok; hook vitest 121 ok; gates 49/50 (#456).
