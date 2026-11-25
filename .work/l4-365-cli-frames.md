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
- Coordinator re-review of round 1 fixes, then landing into sp4c-edit-breadth.

## Blockers/questions
- Owner call (not built): OS-sandbox read denial of the frame folders for withheld sessions.

## Last verification
- pnpm typecheck (apps/finisherd): pass.
- vitest, 15 affected files (review round 1): 430 passed, 3 skipped. The three Codex session
  files need a short TMPDIR (their Unix socket path passes 108 bytes under ~/.cache/...).
