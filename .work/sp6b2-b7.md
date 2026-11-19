# sp6b2-b7 (6B-2 Batch B: Task 7, the AV1 state machine)

Goal: Task 7 of the 6B-2 plan (revision 5): stateless AV1 machine (`stateless/av1/`), the
`av1w` test OBU writer and structural streams (`testing/`), testing-only SVT-AV1 knobs.
Plan: docs/superpowers/plans/2026-11-17-sub-project-6b2-stateless-platform-codecs.md

Status: implemented; 13 tests in `tests/stateless_av1.rs` pass. Branched from sp6b2-b (Task 5).
Next step: merge into sp6b2-b beside Task 6 (VP9); then Task 8 (fuzz) seeds from `av1_streams`.
Blockers/questions: owner — keep the testing-only `open_av1_fixture_encoder` (policy-checked,
  outside `open_encoder`) or add it to `check-encoder-call-sites.mjs`'s list (recommended).
Open: parser bug — `Parser::read_obu`'s `ObuAction::Drop(n)` counts only the OBU header and
  size field; the machine skips dropped OBUs by their own framing. Record a PATCHES.md patch.
Open: `stateless/mod.rs` now declares `pub mod av1` (was `pub(crate)`): merge with Task 6's line.
Open: not exercised: superres, spatial layers, a sequence change mid-stream, show-existing of
  a key frame on hardware (Task 18 bench).
Last verification: see the commit message.
