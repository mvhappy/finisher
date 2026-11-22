# p3-454-acl-growth

## Goal
#454: the shared runtime's DACL stops growing one ACE per plugin container; brokers of
different processes no longer race on one DACL.

## Status
- 7C plan Task 17 decided (Fable, 2026-11-22: A1, B1, C1, D1); spec 7 §8.4 note.
- A: node plugin's runtime -> toolchain capability (`SandboxSpawner` keeps current_exe).
- B: `windows::dacl_lock` (`Local\finisher-acl-dacl`) around every DACL RMW; 122 retried.
- D: follow-up #463.

## Next step
- Codex review; Linux full set; land; close #454.

## Blockers/questions
- None.

## Last verification
- Linux: fin-sandbox job_grants 7, spawner_acl 4; clippy for x86_64-pc-windows-gnu clean.
- Windows (25e5b4d1d): acl_race_windows fails without the lock (child grant panics, 3/3),
  passes with it (3/3); spawner_acl 4, spawner_windows 1, container_windows 20,
  node_windows 7, escape_windows 8, fin-node acl_broker 29; plugin vitest 319 passed;
  node.exe: 891 container ACEs before (reset by hand), 0 after the plugin tests.
- Windows clippy --all-targets: only #449's known `PluginInput` unused import.
