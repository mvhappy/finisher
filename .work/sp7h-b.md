# sp7h-b: 7H Batch B (runner, Tasks 6-8)

## Goal
Plan docs/superpowers/plans/2026-11-17-sub-project-7h-eval-harness.md Batch B: trigger eval, eval server and run driver with resume, subscription guard. Land on sp4c-edit-breadth. Open notes from Batch A: issue #168 comment.

## Status
- Batch A landed (c7169f4c)
- Task 7 started before Task 6: the runner sends the eval tag only behind a flag until Task 6 lands (one-line switch + test then)
- Task 6: branch sp7h-t6-trigger from integration after 7E AM-0 lands (est. 2026-11-20/21); 7E-2 reviews; migration number after AM-0
- Task 7 merged (f944ff0f): eval server, driver, resume; fake + local; 101 eval tests + e2e pass
- Task 6 switch: EVAL_TAG_SUPPORTED=true in drive.ts + replace placeholder test
- Task 8 merged (3c5d86f2): guard, ledger, run.ts, deep-run-folder server data outside archive/ (run.json serverData)
- Task 11 merged (24fd1b89): 4 tasks pass oracle/null; `pnpm eval check` wired
- undo-wrong-edit: fin undo is own-author newest-first, revert undoes merges only; decision: state check (new predicate: final == setup replayed without the labelled line; runner builds that snapshot); delegated (sp7h-t11b-undo)
- setup.ts `--generate <kind> <path>` writes media via fin-node test-hooks build (CLI runs need that build); review item
- reframe-9x16 gap: a 7.2 s timeline from other parts of the asset passes (README)
- Task 9 note: e2e cli-guard.mjs refuses a real Claude CLI; eval server needs its own check
- Task 11 note: setup lines label a tx with a leading `--label <name>` (setup.ts)

- Batch B review fixed on sp7h-b-fix (all 14 items); the three at-merge items done 2026-11-20

## Next step
- 2026-11-20: Codex review's 3 blockers fixed (matchesReplay link groups; replay id shift and label count as task errors, __proto__ label; startServer awaits exit on failure). Coordinator: full set (gates, e2e, pnpm eval check), land.
- Task 6 is not in this landing: its migration number follows U2 (DB 11 on u2-s1); own branch sp7h-t6-trigger after U2 (follow-up issue).

## Blockers/questions
- Task 6 lands: set EVAL_TAG_SUPPORTED in drive.ts, assert tag + trigger in drive.test.ts
- Task 9: startServer guard (cli-guard.mjs) refuses a real claude; the eval server needs its own switch check

## Last verification
- 2026-11-20 on the re-merged head: cargo test 5747/0, clippy clean, vitest 6007 passed + 1 failed (a too-broad test regex, fixed: check.test.ts 9/9), gates 47/47. Codex review 3 rounds; last blocker (close deadline) fixed after it.
