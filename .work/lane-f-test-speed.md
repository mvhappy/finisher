# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).
Plan: docs/superpowers/plans/2026-11-27-test-speed.md (landed 0f966194f), tasks #851-#858.

Status:
- Held: #851 nextest (config landed; dotfiles mise 75635c1 fleet-wide), #854 typecheck stalls,
  #857 option A (owner yes): pilot live on pc-worker-ubuntu (dotfiles e2d8a8a, hostname gate). Lane a: #856 macOS RAM disk. Lane b: #852 addon.
- Done: #858 measurement script (Claude + Codex), #853 gates parallel (lane b).

Next step:
- Pilot started (UTC time in scratch pilot-start.txt); ~4 h later compare transcripts on pc-worker
  (before snapshot: 25.8 h test/build of 72 h active), then drop the hostname gate (all machines),
  check the Windows profile script, tell L4 the nextest command; close #851 #855 #857.
- Lane a: fin-store nextest trial on the Mac once chezmoi update + mise install ran there.
- #854: catch a tsc stall (wall >> CPU): CPU, RSS, major faults, MemAvailable, other tsc.

Blockers/questions: none (owner said yes to nextest and A).

Last verification: land-check passed for 0f966194f; node --test scripts/dev/ 6/6.
