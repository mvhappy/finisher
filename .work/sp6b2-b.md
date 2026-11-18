# sp6b2-b (6B-2 Batch B: Task 5)

Goal: Task 5 of the 6B-2 plan (revision 4): stateless decoder frame, backend seam, framing guard,
three recorded patches to the trimmed cros-codecs copy, DecoderSession hang guard, DECODER_HUNG.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: failing tests and interface seams committed; not yet run (blocked on disk, see below).
- Tests: fin-codecs tests/{stateless_core,decoder_session,cros_patches}.rs; fin-jobs
  worker_runtime `warm_family_retiring_after_its_job_exits_0_without_ready`; fin-workers
  media_look `warm_worker_retired_after_decoder_hang`; DECODER_HUNG in fin output_tests and
  finisherd console.test.ts.
- Seams: stateless/{mod,surfaces,output,decoder,recording}.rs (decoder lacks guard+poisoning),
  stateless/guard.rs (stub check), session_decode.rs (stub session), VideoDecoder
  send_sync/take_restart/set_cancel, DecoderBackend::open_local, registry session predicate,
  Family::retire_after_job (not yet used by run_job), fake HangAfter/RemovedAfter.
- PATCHES.md entries written; the parser.rs patches themselves are not applied yet.
Next step: run the red tests (see them fail), then implement: guard framing, decoder
  catch_unwind+poison, session runner/replay/hang, FrameReader restart, cros-codecs patches,
  fin-jobs run_job retire, fin-workers retire + `hang` fake behaviour, exit-code tables
  (output_codes_media.rs, exit-codes.ts).
Blockers/questions: disk under 25 GB free on the shared VM (21 GB at 2026-11-18 17:30 CET).
Last verification: none (fin-codecs lib compile error in a stub fixed, not re-run).
