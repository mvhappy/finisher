# sp6b2-b (6B-2 Batch B: Task 5)

Goal: Task 5 of the 6B-2 plan (revision 4): stateless decoder frame, backend seam, framing guard,
three recorded patches to the trimmed cros-codecs copy, DecoderSession hang guard, DECODER_HUNG.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: implemented; targeted tests green (fin-codecs stateless_core, decoder_session,
  cros_patches, registry, reader, cros_trim; fin-jobs worker_runtime; fin output codes;
  fin-workers media_look warm_worker_retired_after_decoder_hang on lavapipe).
Next step: full verification (clippy, all fin-codecs/fin/fin-jobs tests, media_look, vitest
  console, gates, test:gates), Windows cross-check; then stop for review (Tasks 6-7 follow).
Blockers/questions: VM disk at 3 GB free (2026-11-18 ~20:45 CET); full verification not run.
Open: job kinds do not yet pass their cancel token to FrameReader::set_cancel (Task 12).
Last verification: targeted tests above, 2026-11-18 evening CET.
