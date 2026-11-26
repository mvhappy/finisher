# xcut-t7-media-kinds

## Goal
Arch-registries plan Task 7 (#230): one descriptor per media job kind, generated kind tables.

## Status
- Refactor done; sp4c (with l4-224's media.probe) merged in; media.probe is kinds/probe.rs (ORDER 35).
- Review fixes B1, S1, O1-O5, nit applied. Not merged into sp4c (by instruction).

## Next step
- Task 8 (finisherd per-kind registration), separate branch.

## Blockers/questions
- fu-84-qos-deadlines merge: add "test.qos", to OTHER_JOB_KINDS (names_jobs.rs) after "test.fail",.

## Last verification
- O5 (merged tree 5295b599b): restored kinds_pin (+ media.probe) passes with and without test-hooks;
  job_kinds_pin (+ media.probe) passes; both deleted again.
- pnpm regen --merge: git diff --exit-code home/sp4c-edit-breadth -- packages/core-types empty.
- Re-verified on 586e9dac4: fin-media+fin-core pass; fin-node pass, with test-hooks only
  media_matte_sweep fails (pre-existing, case-insensitive FS); media_look 32 pass; jobhost vitest
  24 pass 1 skip; emitter tests 8 pass; pnpm gates 57 pass. Again on db399cea4: emitter 8, gates 57.
