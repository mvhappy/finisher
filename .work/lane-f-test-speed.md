# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).
Plan: docs/superpowers/plans/2026-11-27-test-speed.md (landed 0f966194f), tasks #851-#858.

Status:
- Held: #851 nextest (config landed; dotfiles mise 75635c1 fleet-wide),
  #857 option A (owner yes): pilot live on pc-worker-ubuntu (dotfiles e2d8a8a, hostname gate).
- Lane b: #852 addon. #856 closed, not adopted.
- Done: #858 measurement script (Claude + Codex), #853 gates parallel (lane b), #854 (landed).

Next step:
- f-harness-waits (656c6847e): land check re-running (claude-m switch); submit if green, tell lane e (#1003-#1007 build on it).
- f-987-crash-loop: message amended locally (bf6790ac0, hardening not cause); force-push awaits owner OK.
- Option A on every machine (dotfiles e70680a); orch to have each machine run chezmoi update.
- Real-work pilot comparison: b's first cut (06:56-13:04) has 17 cargo runs, too thin; b reruns
  its driver after a busy afternoon, then the table goes into plan Task 7.
- Land-check per-entry time before/after A + nextest (L4 wiring): from L4's runner logs.
  Before: fu-849-tip-rest 97m53s (rust build 30m, rust tests 21m, vitest 14m, gates 12m).
- Release incremental: inconclusive here (load 17-38); L4 to A/B on the runner's entries.

Blockers/questions: none (waiting on L4's runner-log summary).

Last verification: node --test check-typecheck + gate-runner 20/20; typecheck gate 17 s / 23 s single.
