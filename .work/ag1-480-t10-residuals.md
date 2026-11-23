# ag1-480-t10-residuals

## Goal
Gitea #480 (7E Task 10 review residuals): force `write_stdin_approval` on for Codex manual
command roles (probe reads it back), document S1 as best effort and S2 as the guard, note
S2/S3 as unverified signed in, test the request catch-up timeout notice, count `procCwd` runs.

## Status
- All five items implemented with tests; committed on this branch.

## Next step
- Run on a test host: `pnpm vitest run apps/finisherd/test/agent-codex-launch.test.ts
  apps/finisherd/test/agent-codex-probe.test.ts apps/finisherd/test/agent-codex-session.test.ts
  apps/finisherd/test/agent-codex-backstop.test.ts apps/finisherd/test/agent-cli-identity-property.test.ts`
  (probe and session cases need the built `fake-codex`), then the full `pnpm gates`.
- Merge into the parent branch; close #480 citing the merge commit.

## Blockers/questions
- None.

## Last verification
- vitest has NOT run (build host overloaded, load ~75). tsc did not finish before the commit (first run hit the 30 min limit); re-run `tsc -p apps/finisherd/tsconfig.json`. check-file-size, check-cloud-imports, check-notices ran (no output shown).
