# sp6e-j — 6E Batch J, Linux tasks (32, 30, 31)

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6e-export.md` Batch J: Task 32 (template
`video.encoder: "software"`), Task 30 (`media.encoderQuality` per-machine check), Task 31
(chooser + `encoder_allowed` under OD4). Gitea #145, #143, #144.

## Status
- Tasks 32, 30, 31 verified on Linux; integration (6E Task 20) merged in; review fixes done:
  one hardware rule (plan's `software` list), verdict-only check results, e2e step 5
  requalifies on macOS, a 60 s wait for a running check (own commit, owner may overrule)

## Next step
Mac run (coordinator): Task 20's rows and `unqualified_videotoolbox_refused_not_qualified`,
`pnpm e2e render`. Then review and merge Batch J; Tasks 33 (Windows), 34 (macOS).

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
- 2026-11-19 CET, after the integration merge: cargo test fin-media --features testing green;
  fin-workers --features testing --bins 137 ok; fin-codecs --test registry 15 ok; fin-node
  --test render_prepare 24 ok; clippy (4 crates, --all-targets, -D warnings) clean, also the
  macOS-only rows with their cfg read as unix; fmt ok; vitest media-render + encoder-quality
  5 files 91 ok; tsc finisherd ok; gates 41/41. `pnpm e2e render` skips here (no Vulkan ICD,
  no lavapipe on this host): run it on a host with FIN_GPU.
