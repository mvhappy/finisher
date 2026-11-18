# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Task 32: committed, verified (Rust)
- Task 30: committed, verified
- Task 31: committed UNBUILT and UNTESTED (both test runs died queued for the heavy lock under
  load ~370; the 22:15 CET stop came first)

## Next step
Task 31: build and run `cargo test -p fin-media --features testing`, `-p fin-workers
--features testing --bins`, `-p fin-codecs --features testing --test registry`, `-p fin-node
--test render_prepare`, then vitest media-render files, `tsc -p apps/finisherd`, `pnpm gates`;
fix what fails.

## Blockers/questions
- Task 32 takes host API 1.5 (`formatTemplates[].video.encoder`); a branch landing first that
  also takes 1.5 needs renumbering at merge.
- Task 31 changes `encoder_allowed` for Export: Windows/macOS-only tests that expect a gpu
  encoder refused for export (`mf_encode.rs` hardware_mft_never_export) are Task 33/34's to
  replace; not runnable here.
- Task 30: the worker's quality key can only check adapter ids + check version (driver and OS
  build are server-side, in server data); `requalify` rides `server.read` like caps.
- Audio GPU policy unchanged (OD4 names video encoders only).

## Last verification
- Task 31: none (only `node scripts/check-encoder-call-sites.mjs` ok, line limits ok).
- Task 30: cargo test -p fin-media -p fin-workers --features testing green but family_test
  sleep_echo_and_flood under plain flock (inherited lock fd); vitest 5 files green; gates 40/40.
- Task 32: cargo test -p fin-media -p fin-plugin-api -p fin: green except fin's server-test guard
  (needs the fin-node build).
