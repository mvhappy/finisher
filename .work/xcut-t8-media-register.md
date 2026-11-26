# xcut-t8-media-register

Goal: #230 plan Task 8, each media kind registers itself; `media.register.ts` orders them.

Status: review fixes done; sp4c-edit-breadth merged in with l4-778 (`media.exportCheck` registers itself; `renderKindDeps` forwards `mediaProbes`) and l4-218 (no registration change). Ready to land.

Next step: the lead lands it into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: tsc clean; vitest 28 files (Task 8 tests, media-export-check, media-original-fs*) passed bar agent-jobs-modes (fixed by sp4c a52bcf2e9, merged; passes); pnpm gates 56/57: check-clippy-config fails on sp4c too (export_check.rs, #778).
