# tasks-retire

## Goal
Retire TASKS.md (owner decision 2026-11-18): open items become Gitea issues, owner decisions go into
specs or docs/decisions, every tracked reference points at Gitea issues or the spec, then delete it.

## Status
- Issues #34–#236 created from TASKS.md (labels by stream or sub-project); #179 closed as a
  duplicate of #174; #229 (XCUT-6) closed, fixed by 9ec1131c on integration.
- Owner decisions carried into specs and docs/decisions/process.md (committed).
- References in plans and code comments rewritten (uncommitted); specs and README in progress.

## Next step
- Commit the reference rewrite with the TASKS.md deletion; merge integration; gates; push; fast-forward.

## Blockers/questions
- The frozen migration `apps/finisherd/src/control/migrations/plugins/0002.ts` keeps its
  "a TASKS follow-up" comment ("Frozen once merged: never edit").

## Last verification
- None yet.
