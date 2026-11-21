# sp6b2-w (6B-2 Batch W: Windows D3D11VA, Tasks 11–14)

Goal: Batch W of the 6B-2 plan (revision 5), software halves first, then the Windows GPU bench.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: Tasks 11 and 12 software halves done (Task 12: `d3d11va/{decode.rs, dxva/}`,
  `sys/decoder.rs`, `testing::dxva`, `tests/{dxva_fill, d3d11va_decode}.rs`,
  `tests/golden/dxva/`, fuzz `dxva_fill`); merged with integration fd9c21fb.
Next step: Windows GPU bench (PC off by owner decision): the checks below, then Task 13.
Blockers/questions: none; all Windows code (`d3d11va/sys/`) is unverified on Windows.
Bench 1: `cargo check`/clippy `-D warnings` for `x86_64-pc-windows-msvc` (here only -gnu).
Bench 2 (Task 11): `FIN_REQUIRE_D3D11VA=1 cargo test -p fin-codecs --features testing --test
  d3d11va_device` (record `real_device_caps_recorded`'s caps by GPU class) and
  `d3d11va::sys::tests`; confirm WARP refuses with `DXGI_ERROR_UNSUPPORTED`.
Bench 3 (Task 12): `FIN_REQUIRE_D3D11VA=1 cargo test -p fin-codecs --features testing --test
  d3d11va_decode`: `t3_vp9_equals_libvpx_md5` (all 4:2:0 vectors; profile 2 where listed),
  `t3_av1_equals_dav1d` (8-bit 320x180/330x186, 48 frames, quantiser matrices, 10-bit),
  `t3_av1_film_grain_equals_dav1d`, `t3_av1_global_motion_equals_dav1d` (issue #280),
  `random_access_through_frame_reader`, `t3_real_footage` (set FIN_MEDIA_FIXTURES).
Bench 4: if bench 3 is all green, rerun with `FIN_BLESS_DXVA=1`: the T3 rows rewrite
  `tests/golden/dxva/*.json` (`source: bench`, every frame); commit them, then `tests/dxva_fill.rs`
  must pass on Linux against them.
Bench 5: watch for, and record if seen: `E_PENDING` from DecoderBeginFrame, `bufferTooSmall`
  (GetDecoderBuffer sizes), a refused empty slot on an intra frame (issue #280: intra frames
  pass refreshed slots as 0xFF), AV1 tile `DataOffset` rejected on multi-group streams.
Open: decoder buffers are copied whole per picture (bitstream padded to 128 B); one
  `SubmitDecoderBuffers` per picture at end_picture (spike-proven layout, not multi-submit).
Open: VP9 colour from the bitstream (matrix and range only); AV1 from the colour config.
Open: surface alignment is FFmpeg's (VP9 16, AV1 128), not bench-measured.
Open: Windows without `testing` warns on 3 pre-existing unused `mf` items (`hide_media_foundation`,
  `stall_hardware`): `-D warnings` fails there; not from this branch.
Open (from sp6b2-b): job kinds pass their cancel token to FrameReader::set_cancel (Task 13).
Open: cros-codecs patch 14 (frame id difference below zero) came from the dxva_fill fuzz run.
Last verification (Linux, merged with integration fd9c21fb): fin-codecs tests (testing) 254/254;
  clippy -D warnings Linux and x86_64-pc-windows-gnu (check-only sys builds); fmt; gates 50/50;
  gate tests 647 pass, 4 skipped; dxva_fill fuzz 60 s, 1.70 M runs, no finding after patch 14.
