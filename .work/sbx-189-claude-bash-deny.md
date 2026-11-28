# sbx-189-claude-bash-deny

## Goal
#189 (owner 2026-11-28, option a widened): Claude Code instance settings carry `Read` deny rules
generated from `sandboxAgentDenyRead` minus the CLI home (every spelling), Bash holes for the
session's own folders, a refused canary read in the per-version Bash proof, and the MCP/hooks
residual recorded.

## Status
- Real CLI (2.1.325, 2.1.327, 2.1.330, macOS 27): `Read(//p/**)` denies Bash reads (cat, head,
  python, ls); `sandbox.filesystem.allowRead` re-opens holes; `/tmp` spelling covers `/private/tmp`.
- Implementing: read-deny rules, launch schema, proof canary, probe flag, posture allowRead.

## Next step
- Tests + code, then spec 7 §8.6.4/§25.4, real-CLI verification, gates.

## Blockers/questions
- none

## Last verification
- none yet
