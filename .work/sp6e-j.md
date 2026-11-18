# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Task 32: committed (Rust green; TS tests pending the fin-node test build)
- Task 30: committed
- Task 31: in progress

## Next step
Task 31: policy, chooser (qualified hw first, softwareOnly, notQualified), worker backstop,
report `qualified`, render params from finisherd.

## Blockers/questions
- Task 32 takes host API 1.5 (`formatTemplates[].video.encoder`); a branch landing first that
  also takes 1.5 needs renumbering at merge.
- Task 30: the worker's quality key can only check adapter ids + check version (driver and OS
  build are server-side, in server data); `requalify` rides `server.read` like caps.

## Last verification
- Task 30: cargo test -p fin-media -p fin-workers --features testing green but family_test
  sleep_echo_and_flood under flock (inherited lock fd; passes without flock); vitest 5 files
  green; gates 40/40.
- Task 32: cargo test -p fin-media -p fin-plugin-api -p fin: green except fin's server-test guard
  (needs the fin-node build)
