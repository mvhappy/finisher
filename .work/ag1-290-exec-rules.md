# ag1-290-exec-rules

Goal: #290, the user's Codex exec-policy allow rules. Manual mode refuses the instance; auto mode notices it once (owner, 2026-11-23).

Status: implemented, and the fixes from the review of 75df2b865 are in (5757edb1d): nested calls, the system layer, links, docs and more tests. The tests are written but not run yet.

Next step: run `apps/finisherd/test/agent-codex-exec-rules.test.ts`, then agent-codex-session and agent-codex-auto. Fix what fails, then merge into integration.

Blockers/questions:
- The layer list (system, home, project) follows the issue's reading of `policy_files()`; it is not re-checked against the source.

Last verification: apps/finisherd `tsc` and check-file-size, check-module-escapes, check-cloud-imports, check-commit-messages pass. Vitest not run (host busy).
