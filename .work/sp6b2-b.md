# sp6b2-b (6B-2 Batch B: the portable stateless core, Tasks 5–8)

Goal: Batch B of the 6B-2 plan (revision 5): stateless decoder frame and hang guard (5), VP9
(6) and AV1 (7) state machines, fuzz targets (8).
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: Tasks 5, 6, 7 and 8 done. Task 8 also landed two Task 7 follow-ups: the encoder
  call-site gate covers `open_av1_fixture_encoder`, and PATCHES.md patch 5 (dropped AV1 OBU
  length; the machine's own-framing workaround removed). Fuzzing found five AV1 parser
  panics, fixed as PATCHES.md 6–10 with regression seeds; then 60 s per target clean.
  Task 6–8 review fixes (branch sp6b2-b-fix, fast-forwarded here): AV1 frame/reference size
  checks, parser reset per packet, failed frames empty their slots, VP9 previous surface held;
  PATCHES.md 11–13 (show-existing order hint, > 64 non-uniform tiles, global motion decoding).
Next step: coordinator check of the review fixes, then Batch C (Task 9 onward).
Blockers/questions: none.
Open: the build VM has no nightly toolchain and no cargo-fuzz: the targets were built with
  cargo-fuzz's flags on stable (`RUSTC_BOOTSTRAP=1`) and run as libFuzzer binaries.
Open: the first `nightly.yml` run with the `fin-codecs` fuzz steps (submodules, cmake, nasm,
  60 min timeout) has never run on GitHub (issue #237's kind of gap).
Open: `dxva_fill` fuzz target joins with Task 12 (note in `crates/fin-codecs/fuzz/Cargo.toml`
  and `nightly.yml`).
Open: job kinds do not yet pass their cancel token to FrameReader::set_cancel (Task 12/13).
Open: a backend's download deadline must be shorter than the session's (Tasks 11/12).
Open: Task 12 builds `Vp9Machine` with `Vp9Options { ref_scaling }` from the D3D11VA caps.
Open: a VP9 size increase while references are held is `refScaling` (Cx::alloc); not
  exercised by any committed vector or on the bench.
Open: AV1 not exercised: superres, spatial layers, a sequence change mid-stream, show-existing
  of a key frame on hardware (Task 18 bench).
Open: DecoderSession clones the whole VideoTrack (sample table included) once per session;
  not contained to change (SampleTable cannot be empty), left as is.
Open: Windows cross-check stops in fin-svt-sys's build script (no MinGW g++ on this host).
Open: AV1 global motion was mis-decoded upstream (PATCHES.md 13); SVT-AV1 clips on the bench
  passed, so they likely carry none: Task 12/18 should add a global-motion clip to the T3 rows.
Last verification: see the review-fix commit message.
