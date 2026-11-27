# arch-317-gates-required (client-gates plan Task 7, #843, #317, arch D49)

## Goal
The client-path and skew harness runs are gates: a `client-gates` job in
`.github/workflows/preview.yml` runs both specs in all three shells with the REQUIRE variables,
and `scripts/check-client-gates.mjs` (static half in `pnpm gates`, `--report` half in the job)
fails on a skip, a missing step or row, or a job that does not run them so.

## Status
- Checker, its tests and the gates registration: done.
- Workflow job, plan "As built" notes, spec notes (7.3): done.
- Local run of the job's commands: in progress.

## Next step
- Run `pnpm --filter @finisher/preview harness client-path skew --reporter=list,json` with the
  REQUIRE variables, then `check-client-gates.mjs --report` on its JSON.

## Blockers/questions
- Owner: push to GitHub, see `client-gates` green, mark `preview` and `client-gates` required
  on the integration branch, see a red run refused (7.4, plan Review fix 4).

## Last verification
- `node --test scripts/check-client-gates.test.mjs`: 7 pass (failed first: module missing;
  mutation with empty findings: all five named tests fail).
