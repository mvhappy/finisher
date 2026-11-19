# win-followups

## Goal
Windows follow-ups #188, #205, #206 (code now), then #207 and the free #234 rows on the Windows PC.

## Status
- #188: tests/escape_windows.rs (plugin, worker, hook) + probe ops (probe/windows_escape.rs); plan 7C Decision 27 rewritten. Never compiled (no msvc target on the Linux VM).
- #205: engine.test event-loop case strict-only; control_store_budget and dispatch already follow the pattern; docs/manual-testing/windows-test-runs.md written (README pointer owed: README is touched by sp7e2-am0b).
- #206: Windows-only rule in watch.ts (a known directory's own change rescans it); Linux/macOS paths unchanged.
- #207, #234: wait for the PC in Windows.

## Windows runs owed (non-elevated, Task Scheduler)
- cargo clippy -p fin-sandbox --all-targets --all-features -- -D warnings; fix compile/lint issues.
- cargo test -p fin-sandbox --features test-hooks --test escape_windows (and container_windows, spawner_windows): any refusal that does not happen is a finding (new issue), never loosen.
- Check LAN case: blocked connect must not be 10061; loopback listener gets nothing.
- vitest apps/finisherd/test/library/watch.test.ts (all pass, incl. the new rename/change case).
- Full pnpm test: record control_store_budget and dispatch p50 figures; raise the non-strict 25 ms bounds only if Windows needs it.
- #207: credentials.test.ts revoke_closes_live_connections x20.
- #234 rows 4A, 5A, 5B (both), 5C (only if Defender for Endpoint present), 5D budget, 5E, 6A.

## Blockers/questions
- The Windows PC runs Ubuntu today; the coordinator schedules the Windows runs with the owner.

## Last verification
- Linux VM: node --test scripts/sandbox-suite.test.mjs pass; check-commit-messages, check-file-size pass. Nothing built or run on Windows.
