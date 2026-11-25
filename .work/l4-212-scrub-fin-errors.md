# l4-212-scrub-fin-errors

## Goal
#212: the built-in agent's `fin` tool hands the model no host path: stderrTail and all a failed
fin printed (error JSON, other JSON, text) scrubbed like hook notices; only the error's
top-level code and class kept verbatim.

## Status
- `agent/builtin/fin-scrub.ts`: workspace and project relative to the workspace (`../../a`),
  server data, its endpoint, the home and other paths `<path>`; keys scrubbed too.
- `plugins/scrub.ts`: PATH_LIKE takes path parts in any script; `rebase` (shared with hooks)
  only at a boundary.
- Review round 1 (blockers 1-2, should-fix 3-4, optional 5-9) addressed.

## Next step
- Coordinator re-review; land into sp4c-edit-breadth.

## Blockers/questions
- None.

## Residuals
- An unquoted POSIX path's rest after a space (`<path> Share/a.mov`), as hook notices.
- A cut stderr tail with no line break keeps a first run without a separator.

## Last verification
- vitest agent-fin-scrub, agent-tools, hooks-engine, plugins-log-scrub, plugins-review,
  plugins-calls, plugins-hooks, media-vetted, agent-builtin-rules, agent-builtin-loop: green;
  finisherd typecheck clean.
