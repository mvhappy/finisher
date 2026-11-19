# sp6b2-w (6B-2 Batch W: Windows D3D11VA, Tasks 11–14)

Goal: Batch W of the 6B-2 plan (revision 5), software halves first, then the Windows GPU bench.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: Task 11 software half done (`d3d11va/{mod, adapter, caps, surfaces, download}.rs`,
  `sys/` for Windows, `testing::d3d11va_fake`, `tests/d3d11va_device.rs`).
Next step: Windows PC: `cargo check`/clippy for `x86_64-pc-windows-msvc`, then the bench rows
  (below); then Task 12.
Blockers/questions: none.
Open: `d3d11va/sys/` is unverified on Windows (written against `windows` 0.62.2's source;
  clippy-clean here for `x86_64-pc-windows-gnu`, `FIN_*_CHECK_ONLY=1` sys builds).
Open: Windows without `testing` warns on 3 pre-existing unused `mf` items (`hide_media_foundation`,
  `stall_hardware`): `-D warnings` fails there; not from this branch.
Open: bench rows, `FIN_REQUIRE_D3D11VA=1 cargo test -p fin-codecs --features testing --test
  d3d11va_device`: `real_device_caps_recorded` (record the printed caps by GPU class),
  `download_nv12_strides`, `download_p010_msb`, `device_removed_is_typed`; and the unit
  tests `d3d11va::sys::tests` (profile GUIDs and lost codes against the SDK's).
Open: bench must confirm WARP's video-device refusal is `DXGI_ERROR_UNSUPPORTED` from
  D3D11CreateDevice (any other code makes a WARP-only host's choice an error, not `None`).
Open: bench must confirm NV12/P010 CPU-written staging upload + CopySubresourceRegion into a
  decoder-bound array slice works (the download rows' fill path).
Open: Task 12 builds `StatelessDecoder` with `download_deadline(session deadline)` and calls
  `D3d11va::download` with the surface's coded size and the track's colour.
Open: a download that times out answers `GPU_UNAVAILABLE {reason: deviceRemoved, stalledMs}`
  so the session takes its hang path (fallback, replay); review whether a distinct reason is
  wanted (it would need `session_decode`'s predicate to change).
Open: surface alignment is FFmpeg's (VP9 16, AV1 128), not bench-measured.
Open (from sp6b2-b): job kinds pass their cancel token to FrameReader::set_cancel (Task 12/13).
Open (from sp6b2-b): Task 12 builds `Vp9Machine` with `Vp9Options { ref_scaling }` from caps.
Last verification (Linux, merged with sp6b2-b 957443211): fin-codecs tests (testing) all ok
  incl. d3d11va_device 14/14; clippy -D warnings Linux and windows-gnu; fmt; gates 43/43.
