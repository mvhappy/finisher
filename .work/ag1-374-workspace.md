# ag1-374-workspace

## Goal
#374: path rules, the CLI-home guard and the unconfined/plan write check judge against the
workspace captured at sandbox open (real path plus configured spelling), not a per-request realpath.

## Status
- Implemented and type-checked; stacked on ag1-289-cap. Tests written, not yet run.

## Next step
- Run `apps/finisherd/test/agent-workspace-capture.test.ts`, the new case in
  `agent-sandbox-seams.test.ts`, and the path-rule, guard and permission suites; fix any fallout.
- Review: the `given` spelling is `<configured project dir>/workspace/<id>` (registry `dirOf`),
  not the canonical project dir; confirm with the design reviewer.

## Blockers/questions
- `provider-requests.ts` (another stream's file) gained one field and one forwarded spread.

## Last verification
- `tsc -p apps/finisherd/tsconfig.json` clean; check-file-size, check-agent-spawn,
  check-commit-messages (see commit).
