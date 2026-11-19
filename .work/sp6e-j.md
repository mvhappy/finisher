# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Tasks 32, 30, 31: committed and verified on Linux

## Next step
Review and merge Batch J (coordinator). Then Tasks 33 (Windows) and 34 (macOS).

## Blockers/questions
- Task 32 takes host API 1.5 (`formatTemplates[].video.encoder`); a branch landing first that
  also takes 1.5 needs renumbering at merge.
- Task 30: the worker's quality key can only check adapter ids + check version (driver and OS
  build are server-side, in server data); `requalify` rides `server.read` like caps.
- Audio GPU policy unchanged (OD4 names video encoders only).
- Under OD4 an unchecked VideoToolbox hardware encoder (`os`, `hw`) is no export candidate, so a
  Mac exports H.264 only after `media.encoderQuality` passes it (Task 34 adds the software path).
- Windows-only tests now wrong under OD4, Task 33's to replace (compile unchanged; not runnable
  here): `crates/fin-codecs/tests/mf_encode.rs` `hardware_mft_never_export` (Export/QaRender now
  open `mf-hw` through `open_encoder`); its `backend_for` maps Export to `mf-ms`, so
  `ms_mft_round_trip_t5`, `gop_is_closed_and_bounded`, `intra_only_when_asked`,
  `config_is_known_before_the_first_frame` and `cqp_bounds_the_quantiser` skip (or fail under
  `FIN_REQUIRE_PLATFORM_CODECS=1`) on a machine with a vendor MFT;
  `crates/fin-workers/tests/media_render_t5.rs` `windows_h264::hardware_mft_never_chosen_for_export`
  (should still pass: nothing qualified; its doc names the old rule; plan renames it).
- macOS: no fin-workers render test on this branch opens VideoToolbox for export; Task 34's.

## Last verification
- Task 31 (2026-11-19 CET): cargo test fin-media --features testing green; fin-workers
  --features testing --bins 133 ok; fin-codecs --test registry 15 ok; fin-node --test
  render_prepare 24 ok; clippy fin-media/fin-workers/fin-codecs/fin-node --all-targets -D
  warnings clean; cargo fmt --check ok; vitest media-render 4 files 83 ok; tsc finisherd ok;
  gates 40/40.
- Task 30: cargo test -p fin-media -p fin-workers --features testing green; vitest 5 files
  green; gates 40/40.
- Task 32: cargo test -p fin-media -p fin-plugin-api -p fin: green except fin's server-test guard
  (needs the fin-node build).
