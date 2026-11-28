# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status: implemented, reviewed, re-checked and published (finisher-editor/finisher-boundary-v1 @ d131b8048f7f,
  2026-11-28T10:29:11Z; both lock rows `published`, Hub SHA-256s match). Integration merged after publishing.
Next step: on or after 2026-12-05 11:29 CET (plan 8C Task 1: the shipping merge waits until the files are 7 days
  old at their pinned hash) run check-model-age (expect no MODEL_AGE_YOUNG for boundary-*), re-merge integration,
  rerun the targeted checks, drop this file, then `land submit --lane e --task 816`.
Blockers/questions:
- The 7-day age of the published commit (no action until 2026-12-05).
Last verification (2026-11-28, after merging integration incl. schema 14): cargo test -p fin-speech -p fin-analyze
  167 passed, 1 ignored; clippy clean; node --test model-pins/model-age/speech-* 98/98; check-model-pins passes;
  check-model-age: only MODEL_AGE_YOUNG (boundary rows 0 days; the 26 Nov rows too); speech-labels check: only
  "not labelled".
