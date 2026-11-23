# ag1-374-workspace

## Goal
#374: path rules, the CLI-home guard and the unconfined/plan write check judge against the
workspace captured at sandbox open (real path plus configured spelling), not a per-request realpath.

## Status
- Implemented; coordinator run at d64df19d2 green (36 files). Codex review fixes applied:
  captured-workspace search probe, fallback drift check, guard re-reads dirOf, inventory case.

## Next step
- Coordinator: rerun the path-rule, guard and permission suites after the review fixes;
  merge the updated ag1-289-cap base in.
- Review: the `given` spelling is `<configured project dir>/workspace/<id>` (registry `dirOf`),
  not the canonical project dir; confirm with the design reviewer.

## Blockers/questions
- `provider-requests.ts` (another stream's file) gained one field and one forwarded spread.

## Last verification
- `tsc` clean; agent-workspace-capture.test.ts 13/13 (4 new fail without the fixes);
  check-file-size, check-agent-spawn, check-commit-messages pass.
