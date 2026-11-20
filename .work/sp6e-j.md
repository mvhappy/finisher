# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Tasks 32, 30, 31 verified on Linux; integration (6E Task 20) merged in; review fixes done.
  Second review: the 60 s wait is reverted; a running check is named in the `notQualified`
  refusal; a check that judged nothing is not retried this run; prepare plans by the job's pools

- 2026-11-20 final review: 3 blockers. Host API moved to 1.6.0 (integration took 1.5.0 for
  7G Task 9); dual-GPU adapter binding, VideoToolbox software hold, mf-hw kept out of
  qualification until Task 33 (fd783e2f0, 4d677f20e; design by Fable, in plan and spec §6.1).

## Next step
Mac run of the VideoToolbox changes (compile, `vt_software_hold_is_software`, Task 20 rows);
Codex re-review; full set (with `pnpm e2e render` on lavapipe here), land; then Tasks 33 (Windows),
34 (macOS). Mac run done 2026-11-20 on 5604ca741: Task 20 rows, vt_hang (`--bin fin-workers`),
media_render_platform 3/3 ok; the iPhone fixture row skipped (no FIN_MEDIA_FIXTURES there).

## Blockers/questions
- Host API 1.5.0 (Task 32) is also 7G Task 9's (`sp7g-d9-model`): whichever lands second takes
  1.6.0 after merging integration (version constant, `MODEL_SCHEMAS` and its test, changelog).
- Gaps for issues (coordinator files): no UBR in `os.release()` on Windows (OS build key); an
  encoder on an adapter other than `answer.gpu` is keyed only by driver major; the worker's
  backstop checks only the check version and the adapter.
- Audio GPU policy unchanged (OD4 names video encoders only).
- Windows-only tests now wrong under OD4, Task 33's to replace (compile unchanged; not runnable
  here): `crates/fin-codecs/tests/mf_encode.rs` `hardware_mft_never_export` fails (Export and
  QaRender now open `mf-hw` through `open_encoder`); its `backend_for` maps Export to `mf-ms`,
  so `ms_mft_round_trip_t5`, `gop_is_closed_and_bounded`, `intra_only_when_asked`,
  `config_is_known_before_the_first_frame` and `cqp_bounds_the_quantiser` skip (or fail under
  `FIN_REQUIRE_PLATFORM_CODECS=1`) on a machine with a vendor MFT;
  `crates/fin-workers/tests/media_render_t5.rs` `windows_h264::hardware_mft_never_chosen_for_export`
  (should still pass: nothing qualified; its doc names the old rule).

## Last verification
- 2026-11-19 15:31 CET (third review: typed checking refusal, prepare every attempt, checking
  needs an engine): vitest media-render + encoder-quality + jobs/ 33 files 400 ok (2 skipped by
  platform); tsc ok; gates 41/41. Rust unchanged since 14:45: fin-media, fin-workers --bins,
  fin-codecs registry, fin-node render_prepare, clippy (also macOS rows as unix), fmt green.
  `pnpm e2e render` cannot run on this host (no Vulkan ICD): run it on a host with FIN_GPU.
