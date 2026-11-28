# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status: implemented, reviewed and re-checked; waiting on publication. PROTOCOL.md amended and clips.json
  musicCopies filled on 2026-11-28 (owner decision): the testdata/speech-gate/ 7-day clock restarts on landing.
Next step: the owner uploads both files to finisher-editor/finisher-boundary-v1 (steps with the lane); then set
  both rows to `published` (files[].url at that commit, training.published, commitDate), run check-model-pins and
  check-model-age, re-merge integration, rerun the targeted checks and land; the shipping merge waits 7 days from that commit.
Blockers/questions:
- Publication: owner action (upload to Hugging Face).
Last verification (2026-11-28, after merging integration at 5e1782b8b): node --test speech-labels,
  check-model-pins, check-model-age 76/76; speech-labels check: only "not labelled" (198); check-model-pins,
  check-file-size, check-commit-messages pass; cargo test -p fin-speech 132/1 ignored, -p fin-analyze 35;
  clippy clean. Earlier: FIN_REQUIRE_MODELS=1 35/35 (at 70388dcc5); check-model-age fails as expected.
