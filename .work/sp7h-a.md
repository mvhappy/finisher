# sp7h-a: 7H Batch A (foundations, Tasks 1-5)

## Goal
Plan docs/superpowers/plans/2026-11-17-sub-project-7h-eval-harness.md Batch A: tracker, fin-eval schema, fixtures and licence gate, checks, word F1 and process metrics, report. Land on sp4c-edit-breadth.

## Status
- Task 1 merged (2a62b95b)
- Split change: Task 3 also owns words.rs (word table, 50% coverage, word keep F1); Task 4 owns process.rs + record.ts only
- Task 3 (+ words half of 4) merged (c863d04d); Task 2 merged (5be6461c, manifest empty); Task 4 merged (fef0ca62); Task 5 running
- Batch A review (1-4) done: 3 blockers (mute-range gain anywhere, timeline kind, cache symlink) + 8 optional; JS fixes merged (6f2879de); Rust fixes running (sp7h-a-fix-rust); Task 5 delta needs its own review pass
- Spring dropped (sign-in-only download): reframe-9x16 on generated media; film excerpts = whole pinned source + setup clip range (plan edited)
- Review note: eval-types.ts optional fields are `T | null` (fin-core strips null via omitted_not_null)
- Task 6 agreed with 7E-2: option (b), branch sp7h-t6-trigger cut from integration only after AM-0 lands (est. 2026-11-20/21 CET); 7E-2 reviews the diff before landing; take the agent store migration number after AM-0; add contract types beside AM-0's, no reordering
- Shared files: scripts/gates.mjs append-only (7E-2 may add a gate); TASKS.md new 7H section only

## Inputs from 7E-2 (2026-11-18)
- Task 4 pinned_columns: assert only the columns/kinds 7H reads exist (control.db grows: harness-decision node kind, approvals by "harness")
- Tasks 4/7 approvalsAsked: count person-facing cards only, not by "harness" rows
- Tasks 8-10 guard: gate on ProviderInfo.authMethod (claude.ai; chatgpt), not costBasis; refuse console/apiKey/amazonBedrock/unknown; costBasis stays the per-session belt check
- Stop-CLI codes: PROVIDER_RATE_LIMITED, Claude rateLimit notice (status not allowed*), Codex plan-limit code (name due from 7E Task 13)

## Notes for later tasks
- Task 11: crossfade is audio-only in fin-core (dissolve is video); crossfade-all must use dissolve on video or check the audio track
- Task 7: fin has no tx --label; runner writes setup.json {snapshot, labels: {label: txId}}
- Task 5: call fin_eval::checks::score_state; export SetupInput/LayoutsInput/HistoryInput/WordTable/Reference schemas if TS needs them

- Task 12: AMI recipe refuses words without times; may need relaxing

- Task 8: decide PROVIDER_RATE_LIMITED / plan-limit = stop CLI, scored infra not task fail
- Task 11: pin track in crossfade-all checks (transitionAll + itemCount)

## Next step
Merge Task 5; then batch A review (fresh Opus 5.5) and full set; land.

## Blockers/questions
- none

## Last verification
- 2026-11-18 sp7h-a after Task 4 merge: cargo test -p fin-eval 52 pass, clippy, fmt, generated-types drift gate OK
