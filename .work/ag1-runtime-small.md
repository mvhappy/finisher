# ag1-runtime-small

## Goal
Gitea #295 (wire `toolRules` for auto mode's `rulesAdvisory`), #399 (call `ModelGateway.forget`
at a session's terminal end), #373 (rebuild a recovered result as `INTERRUPTED_RESULT`).

## Status
- All three implemented test-first, one commit each; ready for review and merge into integration.

## Next step
- Review, then merge; close #295, #399 and #373 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- vitest (scratch config, single files): agent-claude-auto, agent-codex-auto, agent-builtin-loop,
  agent-runtime, agent-compaction, agent-builtin-images, agent-client-context: all pass.
- `tsc -p apps/finisherd/tsconfig.json`; gates check-file-size, check-cloud-imports,
  check-strip-types, check-module-escapes, check-agent-spawn, check-commit-messages: pass.
