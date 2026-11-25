# l4-212-scrub-fin-errors

## Goal
#212: the built-in agent's `fin` tool hands the model no host path: stderrTail, a failed fin's
text and fin's error JSON (message, fix, hint, details values) scrubbed like hook notices;
code, class and details' machine words (reason, field, kind, code) kept.

## Status
- `agent/builtin/fin-scrub.ts`: workspace relative, project `${project}`, home and other paths `<path>`.
- `plugins/scrub.ts` `rebase` shared with `hooks/engine.ts` (`relativeTo`).
- Tests: `apps/finisherd/test/agent-fin-scrub.test.ts` (Linux- and Windows-style roots, executor).
- Residual: an unquoted POSIX path's rest after a space (`<path> Share/a.mov`), as hook notices.

## Next step
- Coordinator review; land into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- vitest agent-fin-scrub, agent-tools, hooks-engine, plugins-log-scrub, agent-builtin-rules,
  agent-builtin-loop: green; finisherd typecheck clean; new executor tests fail on the base fin-tool.ts.
