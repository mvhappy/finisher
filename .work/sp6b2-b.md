# sp6b2-b (6B-2 Batch B: Task 5)

Goal: Task 5 of the 6B-2 plan (revision 4): stateless decoder frame, backend seam, framing guard,
three recorded patches to the trimmed cros-codecs copy, DecoderSession hang guard, DECODER_HUNG.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: implemented and verified (see Last verification); waiting for review. Tasks 6-7 follow.
Next step: review of Task 5; then Tasks 6 (VP9 machine) and 7 (AV1 machine) on this branch.
Blockers/questions: none.
Open: job kinds do not yet pass their cancel token to FrameReader::set_cancel (Task 12).
Open: Windows cross-check here stops in fin-svt-sys's build script (no MinGW g++ on this host).
Last verification (2026-11-19 CET): fmt; clippy -D warnings (fin-codecs, fin-core, fin,
  fin-workers, fin-jobs); cargo test fin-codecs --features testing, fin (server tests
  skipped), fin-jobs; fin-workers media_look on lavapipe; vitest console.test.ts; gates;
  test:gates.
