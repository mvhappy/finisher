# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).
Plan: docs/superpowers/plans/2026-11-27-test-speed.md (landed 0f966194f), tasks #851-#858.

Status:
- Held: #851 closes with this branch (plan line; land-check on nextest merged d66d5343f),
  #857 option A (owner yes): pilot live on pc-worker-ubuntu (dotfiles e2d8a8a, hostname gate).
- Lane b: #852 addon. #856 closed, not adopted.
- Done: #858 measurement script (Claude + Codex), #853 gates parallel (lane b), #854 (landed).

Next step:
- Queued: f-987-crash-loop (bf6790ac0, pos 3; #987 stays open), f-harness-waits (5c1e23173, pos 6). After landing: wt-done both.
- Option A on every machine (dotfiles e70680a); orch to have each machine run chezmoi update.
- #857 real-work before/after: pc-worker data too thin after 28 Nov (offline); Haiku children run
  measure --split 2026-11-28T11:52:23Z on worker1/worker2/t3code; asked b for its rerun too.
- Submit lane-f-test-speed (closes #851; --split) once #857's table is in the plan.
- Land-check per-entry time before/after A + nextest (L4 wiring): from L4's runner logs.
  Before: fu-849-tip-rest 97m53s (rust build 30m, rust tests 21m, vitest 14m, gates 12m).
- Release incremental: inconclusive here (load 17-38); L4 to A/B on the runner's entries.

Blockers/questions: none (waiting on L4's runner-log summary).

Last verification: f-harness-waits land-check passed 69m15s (pc-worker, 30 Nov). Heavy builds now go to t3code or the Mac (orch c16803).
