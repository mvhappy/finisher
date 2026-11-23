# sp6b2-w (6B-2 Batch W: Windows D3D11VA, Tasks 11–14)

Goal: Batch W of the 6B-2 plan (revision 5): land the software halves of Tasks 11 and 12;
  the Windows GPU bench rows (below) and Tasks 13-14 stay owed as issues.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md
Status: Tasks 11 and 12 software halves done; integration (with Batch C) merged (586b1ccb5). Landing the
  software half (fu-l3); `d3d11va/sys/` is unverified on Windows.
Next step: targeted checks of 906f437ad on pc-worker-ubuntu (olhapi-t3code thrashes: 11 GB RAM,
  swap full); land; file the bench rows below as one issue. Linux clippy passed on 906f437ad.
Blockers/questions: the Windows key (`~/.ssh/finisher_win_pc`) is not on olhapi-t3code, so
  no Windows row ran in the L3 stream (rows owed, not worked around).
Owed bench 1: `cargo check`/clippy `-D warnings` for `x86_64-pc-windows-msvc` (here only -gnu).
Owed bench 2 (Task 11): `FIN_REQUIRE_D3D11VA=1 cargo test -p fin-codecs --features testing
  --test d3d11va_device` (record `real_device_caps_recorded` by GPU class) and
  `d3d11va::sys::tests`; WARP refuses with `DXGI_ERROR_UNSUPPORTED`.
Owed bench 3 (Task 12): `FIN_REQUIRE_D3D11VA=1 ... --test d3d11va_decode` T3 rows (VP9 vs
  libvpx MD5, AV1 vs dav1d incl. film grain and global motion #280, random access, real footage).
Owed bench 4: green bench 3 then `FIN_BLESS_DXVA=1` rewrites `tests/golden/dxva/*.json`.
Owed bench 5: record E_PENDING/WASSTILLDRAWING, bufferTooSmall, refused empty slot on intra (#280), AV1 tile
  DataOffset on multi-group streams.
Owed bench 6: AV1 `StatusReportFeedbackNumber` is our nonzero counter; FFmpeg sends 0 for
  NVIDIA 457.09: check on the bench whether NVIDIA needs 0 (Codex review, kept as is).
Open: one SubmitDecoderBuffers per picture; VP9 colour matrix/range only; surface alignment
  is FFmpeg's (VP9 16, AV1 128), not bench-measured.
Open: Windows without `testing` warns on 3 unused `mf` items: `-D warnings` fails there.
Open: job kinds pass their cancel token to FrameReader::set_cancel (Task 13).
Last verification: 2026-11-22 after 6e7c057ed: fin-codecs tests (testing) 264 pass; clippy -D warnings
  Linux and x86_64-pc-windows-gnu; fmt; cros-codecs trim; file size; dxva_fill fuzz 60 s
  (RUSTC_BOOTSTRAP sancov build, ~2M runs, no crash).
