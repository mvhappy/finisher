# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874 detection; lands first).

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.

## Next step
- Lead review, then land after home/fu-874-followups (not submitted to the land queue by this lane).

## Blockers/questions
- None.

## Last verification
- Review 2 fixes: vitest 12 files (host incl. confined probe/session, session, detect, probe, launch, probe-wiring, console, adapter-switch, hermetic, auto, toolchain, eval codex) pass but the real-binary launcher test (needs .cache/codex; ran only under FIN_REQUIRE_SERVER=1); tsc clean; regen no diff; gates --fast 32/32.
