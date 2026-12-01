# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874 detection; lands first).

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.

## Next step
- Lead review, then land after home/fu-874-followups (not submitted to the land queue by this lane).

## Blockers/questions
- None.

## Next step (also)
- Base home/fu-874-followups moved (lane c f8258d210): rebase only when the lead asks.

## Last verification
- Review 6: fresh fake-codex (heavy, 09:39); cargo test -p fin-agent-fakes 22 suites ok; vitest 11 focused files 218 pass, 1 skip, only the real-binary launcher test fails (needs .cache/codex); tsc clean; regen no diff; gates --fast 32/32.
