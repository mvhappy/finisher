# sp6b2-b (6B-2 Batch B: Task 5)

Goal: Task 5 of the 6B-2 plan (revision 4): stateless decoder frame, backend seam, framing guard,
recorded patches to the trimmed cros-codecs copy, DecoderSession hang guard, DECODER_HUNG.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: Task 5 landed and reviewed; review fixes in progress (VP9 segmentation patch 4,
  pool kept on a size decrease, mid-picture error cleanup, replay tests, hung adapter).
  Module stubs for Tasks 6-7 are committed (stateless/{vp9,av1}, testing/{av1w,av1_streams}).
Next step: Tasks 6 and 7 (fresh agents), each in its own stub module.
Blockers/questions: none.
Open: job kinds do not yet pass their cancel token to FrameReader::set_cancel (Task 12/13).
Open: a backend's download deadline must be shorter than the session's (Tasks 11/12).
Open: DecoderSession clones the whole VideoTrack (sample table included) once per session;
  not contained to change (SampleTable cannot be empty), left as is.
Open: Windows cross-check stops in fin-svt-sys's build script (no MinGW g++ on this host).
Last verification: see the review-fix commit message.
