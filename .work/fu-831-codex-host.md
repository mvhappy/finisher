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
- vitest: launch 28/28; 21 codex/cli/console files (4 fixed, rerun 54/54); host+session+console 62/62.
- cargo test -p fin-agent-fakes -p fin-errors ok; check-codex-pin ok; pnpm regen clean; gates --fast 32/32; tsc clean.
