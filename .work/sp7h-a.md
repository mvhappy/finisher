# sp7h-a: 7H Batch A (foundations, Tasks 1-5)

## Goal
Plan docs/superpowers/plans/2026-11-17-sub-project-7h-eval-harness.md Batch A; land on sp4c-edit-breadth.

## Status
- Tasks 1-4 merged; review of 1-4 done; JS fixes (6f2879de) and Rust fixes (0a4d8bb1) merged
- Task 5 merged (7c5c7613); review 2 (Task 5 + fixes): earlier fixes confirmed; 2 blockers (budget-stop codes, word texts in reasons) + 4 optional on sp7h-a-fix2; full set on 389f7ac8 running (olhapi-t3code)
- Integration merged in (48fd57be): TASKS.md retired; 7H tracker is Gitea #168
- Spring dropped (sign-in-only download); reframe-9x16 on generated media; film excerpts = pinned source + setup clip range
- Task 6 agreed with 7E-2: branch sp7h-t6-trigger from integration after AM-0 lands (est. 2026-11-20/21); 7E-2 reviews; migration number after AM-0; contract types beside AM-0's
- Shared files: scripts/gates.mjs append-only

## Notes for later tasks
- Tasks 4/7: approvalsAsked counts person-facing cards only (not by "harness"); control.db only grows
- Tasks 8-10: gate on ProviderInfo.authMethod (claude.ai; chatgpt), refuse console/apiKey/amazonBedrock/unknown; costBasis per-session belt check
- Task 8: stop-CLI codes PROVIDER_RATE_LIMITED, Claude rateLimit notice (status not allowed*), Codex plan-limit code (name from 7E Task 13); score as infra, not task fail
- Task 7: runner writes setup.json {snapshot, labels: {label: txId}, txIds: [every setup txId]} (fin has no tx --label; onlyUndone fails closed without txIds)
- Task 11: crossfade audio-only, dissolve video-only; pin track in crossfade-all checks
- Task 11: mute-range = unchangedExcept {kinds:[gain], range}; reframe-9x16 = timelineAdded + timeline "@added"; silence floor words::SILENCE_DB (-60, strict <)
- Task 11: mute-range with tone and speech on two tracks needs gainBelow per track; reframe-9x16 itemCount on @added is weak (nested original fails)
- Task 12: AMI recipe refuses words without times; may need relaxing
- Batch review note: eval-types.ts optional fields are `T | null` (fin-core strips null via omitted_not_null)
- VM lacks nasm/meson: fin-node vitest builds fail there; run them on olhapi-t3code

## Next step
Review Task 5 delta; full set (olhapi-t3code, cap 4); remove .work; fast-forward integration; comment on #168.

## Blockers/questions
- none

## Last verification
- 2026-11-18 sp7h-a after Task 4 merge: cargo test -p fin-eval 52 pass, clippy, fmt, generated-types drift gate OK
