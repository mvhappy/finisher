# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Task 32: done (Rust tests green; TS tests pending the fin-node napi build)
- Task 30: not started
- Task 31: not started

## Next step
Task 30: frame-id pattern out of `testing` (shipped check needs it), Qualify purpose, worker kind,
server-data store + caps annotation in finisherd.

## Blockers/questions
- Task 32 takes host API 1.5 (`formatTemplates[].video.encoder`); a branch landing first that
  also takes 1.5 needs renumbering at merge.

## Last verification
- cargo test --no-fail-fast -p fin-media -p fin-plugin-api -p fin (fin-media/testing): all pass
  but fin's server-test guard (no fin-node napi binary built yet)
