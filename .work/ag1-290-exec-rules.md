# ag1-290-exec-rules

Goal: #290, the user's Codex exec-policy allow rules. Manual mode refuses the instance; auto mode notices it once (owner, 2026-11-23).

Status: implemented and committed. Done so far: `codex/exec-rules.ts` (detection, fail closed), the adapter's check before each process start, a spec §7.4 bullet and a §8.6.2 exception. The tests are written but not run yet.

Next step: run `apps/finisherd/test/agent-codex-exec-rules.test.ts`, then the Codex adapter suites (agent-codex-session, agent-codex-auto). Fix what fails, review, and merge into integration.

Blockers/questions:
- The folder scan runs from the workspace up to the filesystem root. Codex stops at the project root and skips untrusted projects, but Finisher parses neither `project_root_markers` nor trust, so the scan fails closed. Confirm this is acceptable.

Last verification: apps/finisherd `tsc` and check-file-size, check-module-escapes, check-cloud-imports pass. Vitest not run (host busy).
