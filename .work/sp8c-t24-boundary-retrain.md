# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status: implemented, reviewed and re-checked (no open blockers); waiting on publication.
Next step: the owner uploads both files to finisher-editor/finisher-boundary-v1 (steps with the lane); then set
  both rows to `published` (files[].url at that commit, training.published, commitDate), run check-model-pins and
  check-model-age, re-merge integration, rerun the targeted checks and land; the shipping merge waits 7 days from that commit.
Blockers/questions:
- Publication: owner action (upload to Hugging Face).
- PROTOCOL.md §1 ("not read yet" for hd-classical, jamendo, rfm) and clips.json `musicCopies`: frozen
  testdata/speech-gate/ revision; the owner decides whether to edit them here.
Last verification (2026-11-28): node --test check-model-pins + check-model-age 61/61; check-model-pins,
  check-notices, check-file-size pass. At cea22ca2e: cargo test -p fin-speech 132/1 ignored, -p fin-analyze 35,
  FIN_REQUIRE_MODELS=1 35/35 (at 70388dcc5), clippy clean; check-model-age fails as expected (rows unpublished).
