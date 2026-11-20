# arch-342-rules-no-reopen

- Goal: #342, command rules resolve `where` only for rules that can decide the call; no engine reopen for `project.list`.
- Status: fix + tests (rules unit, closed-project size from index, server project.list); Codex review blocker (closed project size) fixed; design in plan Task 1, spec §7.2 note.
- Next step: full set (running), re-review of the bytesOver fix, land.
- Blockers/questions: none. Accepted residual: closed project with a manifest over 64 KiB sizes as unknown (fail closed, as rootsOf).
- Last verification: pending (fin-node native build running).
