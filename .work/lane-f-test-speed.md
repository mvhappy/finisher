# lane-f-test-speed

Goal: cut lane time on tests and builds, measured, no test weakened (owner-approved 27 Nov).
Plan: docs/superpowers/plans/2026-11-27-test-speed.md (landed 0f966194f), tasks #851-#858.

Status:
- Held: #851 nextest (config landed; fleet install asked of owner), #854 typecheck stalls,
  #857 incremental (owner asked A/B/C). Lane a: #856 macOS RAM disk. Lane b: #852 addon.
- Done: #858 measurement script (Claude + Codex), #853 gates parallel (lane b).

Next step:
- On the owner's nextest yes: dotfiles mise entry, then tell L4 the command for land-check.
- On the owner's A/B/C: dotfiles env.sh + ~/.cargo/config.toml, lanes.md/AGENTS.md target-dir wording;
  first measure the C-only sccache cold build (needs >40 GB free).
- #854: catch a tsc stall (wall >> CPU): CPU, RSS, major faults, MemAvailable, other tsc.

Blockers/questions: owner answers on nextest install and A/B/C.

Last verification: land-check passed for 0f966194f; node --test scripts/dev/ 6/6.
