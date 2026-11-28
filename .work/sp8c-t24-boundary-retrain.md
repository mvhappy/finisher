# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status:
- Done: data/boundary-{start,end}-v1.bin, cards, `trained` lock rows (pendingPublication), notices, A0 literals
  (bit-equal on macOS arm64 and Linux x86_64); corpus pins + 327 MUSAN files with credits; gate aligned to PROTOCOL §1.
- START_CORRECTOR flipped to the shipped start model (read under `pkg`), analyzer 0.2.0+s5; the end model unused.
- Review fixes: the age gate checks a published trained file's SHA-256 and size at its commit; pending trained
  rows are refused while an analyzer offers a language; every MUSAN licence text checked for restrictions.
- Validation vs MFA under rules::apply: starts 90.7 % clean / 86.9 % music (raw 59.0 / 56.2); ends 97.2 / 92.9
  (raw 93.6 / 88.9). Word limits cap starts at 91.2 % clean (8.5 % of MFA starts lie before the midpoint cut).
Next step: the owner uploads both files to finisher-editor/finisher-boundary-v1 (steps with the lane); then set
  both rows to `published` (files[].url at that commit, training.published, commitDate) and run
  check-model-pins and check-model-age; the shipping merge waits 7 days from that commit.
Blockers/questions:
- Publication: owner action (upload to Hugging Face).
- PROTOCOL.md §1 still says hd-classical, jamendo and rfm are "not read yet", and clips.json `musicCopies` is empty:
  both are in the frozen testdata/speech-gate/ revision; an edit restarts its 7-day clock (owner's call).
- Common Voice: terms accepted 2026-11-27; v1 is trained without it by the owner's choice; a v2 adds uk/pt (a new
  corpus is a manifest + prep + dump + MFA run, no code change).
Last verification (2026-11-28): cargo test -p fin-speech 132 passed / 1 ignored; cargo test -p fin-analyze all
  pass, and with FIN_REQUIRE_MODELS=1 (release, one thread) 35 of 35; clippy fin-speech + fin-analyze clean;
  check-model-pins tests 39/39 and check-model-age tests 22/22; check-model-pins passes; check-model-age fails as
  expected (boundary rows unpublished).
