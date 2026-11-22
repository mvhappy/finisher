# p3-ready-rows

## Goal
#189: `plugin` in READY on Linux and macOS (owner, 2026-11-22: kernel 7.0 and macOS 27 qualify),
the decisions recorded; then Windows after #444; close #189 when all three rows are in.

## Status
- READY rows added; decisions recorded in spec 7 §25.3/§25.5, 7C plan, spec 8 §16.1/§23.5/§24.4,
  8A plan Task 15; tests that assumed the profile off now follow the row.
- Codex review running.
- #444 fix on branch `p3-444-acl` (stacked here): broker whitelist for plugins/tmp and pdata,
  layer default broker, key-shared broker owner (uncommitted unit test pending).

## Next step
- Review findings; land; close #433 on merge (no #433 case failed with the userns restriction back).
- #444: Windows plugin set with the row on; land; Windows row; close #444, #189.
- Queue after: #443 #445 #438 #442 #441 #446 #424 #425 #450, then #449, #448; then land
  win-followups (#205 #206) and mac-hook-ready.

## Blockers/questions
- none

## Last verification
- Linux full set (row on, before f942ce318 and 2587e075a): clippy, fin-node, gates ok; cargo:
  #446 + the spawner_linux assertion (fixed in f942ce318, rerun ok); pnpm: 2 caps asserts (fixed
  in 2587e075a, rerun ok); e2e: plugins, plugin-code ok; auth "journal after purge --all" got 1
  under load, passes 3/3 alone (flaky, to file).
- Mac at 15659129: fin-sandbox, sandbox:suite, vitest, e2e plugin-code, fin plugin tests ok.
