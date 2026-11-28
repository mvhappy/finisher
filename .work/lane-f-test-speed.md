# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).
Plan: docs/superpowers/plans/2026-11-27-test-speed.md (landed 0f966194f), tasks #851-#858.

Status:
- Held: #851 nextest (config landed; dotfiles mise 75635c1 fleet-wide), #854 typecheck stalls,
  #857 option A (owner yes): pilot live on pc-worker-ubuntu (dotfiles e2d8a8a, hostname gate).
- Lane b: #852 addon. #856 closed, not adopted.
- Done: #858 measurement script (Claude + Codex), #853 gates parallel (lane b).

Next step:
- Option A staged on pc-worker-ubuntu + worker2 (dotfiles d1391f4). On orch's go: lift the hostname
  gate for all hosts (Windows has no wrapper setting; land-runner.service unsets the launchers).
- Real-work pilot comparison: too little lane build activity since 06:56 CET; redo when lanes build.
- Land-check per-entry time before/after A + nextest (L4 wiring): from L4's runner logs.
  Before: fu-849-tip-rest 97m53s (rust build 30m, rust tests 21m, vitest 14m, gates 12m).
- Release incremental: inconclusive here (load 17-38); L4 to A/B on the runner's entries.
- #854: no tsc stall in 2 h of sampling; keep the gate serial.

Blockers/questions: orch's go for the fleet-wide gate lift.

Last verification: land-check passed for 0f966194f; node --test scripts/dev/ 6/6.
