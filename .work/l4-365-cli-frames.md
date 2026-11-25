# l4-365-cli-frames

## Goal
#365: agents.frames for Claude Code and Codex sessions (deny the CLI's image reads, tell the
model why, drop the start warning, tests for withheld/sent on both CLIs, spec §4.4 residuals).

## Status
- Code: cli/frames.ts (note, Claude deny rules), claude launch/probe/adapter, codex launch/adapter,
  wiring.ts residual log, settings.ts docs. Spec §4.4/§4.5/O9 updated.
- Tests: test/agent-cli-frames.test.ts (launch level), one adapter case each in
  agent-claude-session.test.ts and agent-codex-session.test.ts.

## Next step
- Run the affected test files; fix failures; push; report to the L4 coordinator.

## Blockers/questions
- Owner call (not built): OS-sandbox read denial of the frame folders for withheld sessions.

## Last verification
- pnpm typecheck (apps/finisherd): pass.
