# ag1-290-exec-rules

Goal: #290, the user's Codex exec-policy allow rules. Manual mode refuses the instance; auto mode notices it once (owner, 2026-11-23).

Status: implemented. The second review's fixes (of 2dac34d0d) are in 7db302453:
- `exec-rules-parse.ts`, a strict whitelist read in one pass;
- both workspaces scanned (as given and as resolved);
- the Windows system layer;
- `O_NONBLOCK` + `fstat`;
- a differential test against the pinned Codex.

The vitest suites are written but not run yet.

Next step: run `agent-codex-exec-rules.test.ts` and `agent-codex-exec-rules-parse.test.ts` (the differential case needs `.cache/codex/0.167.0/<target>/codex`), then agent-codex-session and agent-codex-auto. Then merge into integration.

Blockers/questions:
- The differential test assumes `codex execpolicy check --rules <file> <cmd…>` prints JSON with `"decision": "allow"`. If not, its sanity assertion (the plain allow must be seen) fails.
- The layer list (system, home, project) follows the issue's reading of `policy_files()`; it is not re-checked against the source.

Last verification: apps/finisherd `tsc` and check-file-size, check-module-escapes, check-cloud-imports, check-commit-messages pass. A node strip-types run of the corpus and the timings: no mismatch; 1 MiB inputs at 40–180 ms. Vitest not run.
