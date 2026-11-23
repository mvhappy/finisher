# ag1-290-exec-rules

Goal: #290, the user's Codex exec-policy allow rules. Manual mode refuses the instance; auto mode notices it once (owner, 2026-11-23).

Status: implemented and reviewed twice with no blockers left. The optional fixes from the review of f83666400 are in:
- Windows system dirs (env value and `C:\ProgramData`);
- Codex's 6-parameter signature with `canonical_matching`;
- lazy tokens;
- scan caps of 64 files and 4 MiB;
- the hard-link residual in the docs;
- corpus additions and a `codex` on PATH for the differential test;
- `told` set when the notice is emitted.

Next step: run `agent-codex-exec-rules.test.ts`, `agent-codex-exec-rules-parse.test.ts`, agent-codex-session and agent-codex-auto. Then merge into integration.

Blockers/questions: none. The layers were verified against rust-v0.167.0: system, user and project are the only ones with rules folders, and project layers are the cwd's ancestors up to the project root with the Codex home skipped. Finisher scans a superset on purpose.

Last verification: apps/finisherd `tsc` and check-file-size, check-module-escapes, check-cloud-imports, check-commit-messages pass. A node strip-types run of the 43-case corpus: 0 mismatches. Vitest not run.
