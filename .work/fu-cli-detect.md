# fu-cli-detect (#874)

## Goal
Claude Code detection finds the CLI the way the user's shell does: login PATH, then the server's
PATH, then the usual install folders; Windows native build behind npm shims; registry PATH.

## Status
- Done: login PATH first (POSIX resolver, Windows registry), fallback folders, Windows shim
  scan/mapping, `~/` setting, DETECT_TIMEOUT_MS 20 s; lookup in `agent/claude/locate.ts`.

## Next step
- Lane c: review, then merge into the integration branch.

## Blockers/questions
- None.

## Last verification
- See the final report in this branch's thread.
