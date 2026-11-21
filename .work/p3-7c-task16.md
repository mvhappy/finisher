# p3-7c-task16

## Goal
7C Task 16 (#189) checkpoint: Linux and macOS suite results, the plugin profile's system read
roots (decision A), records in the plan and spec 7 §25.3. READY stays empty; plugin rows land
with 8B Task 16 (#193); Windows on its own branch from win-followups (#188).

## Status
- Plan section "Task 16 execution" written; design review decided A–L (2026-11-21).
- A built: data/<os>/plugin-system.txt, plugin_input takes the list, not_over on read roots,
  spawner_linux test with finisherd's grant shape; suites' plugin controls use the list.

## Next step
- macOS run of this branch: measure the macOS plugin-system list (suite + spawner_macos).
- Record Linux + macOS results in spec 7 §25.3; file E issues (agent/hook/worker rows).
- Full set, Codex review, land.

## Blockers/questions
- Owner (C): macOS rows need a macOS 26 run (owner 2026-11-18); only macOS 27 here.
- F: ABI 3 kernel + Landlock-disabled runs needed before the Linux plugin row (local VM).

## Last verification
- Linux: cargo test -p fin-sandbox --features test-hooks ok; clippy -D warnings ok;
  pnpm sandbox:suite all profiles 0 uncontrolled 0 failed.
