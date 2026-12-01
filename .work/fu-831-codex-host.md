# fu-831-codex-host

Goal: Codex sessions get their tools: the code-mode host from the user's own Codex install, never shipped (#831, owner 2026-11-30).
Base: home/fu-874-followups (lane c's #874 detection; lands first).

## Status
- Launch forces code_mode_host/code_mode_interrupt on for command roles; detection refuses a missing, untrusted or mismatched host (codex/host.ts); spec 7 §4.6 entry.

## Next step
- Finish verification (cargo test fin-agent-fakes/fin-errors, check-codex-pin, pnpm regen, gates --fast); hand back to the lead (no land queue).

## Blockers/questions
- None.

## Last verification
- vitest: launch 28/28; codex/cli/console set 341 pass after fixes (adapter-switch, hermetic, detect, eval codex rerun 54/54).
