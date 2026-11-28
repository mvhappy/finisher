# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status:
- Done: data/boundary-{start,end}-v1.bin, cards, `trained` lock rows (pendingPublication), notices, A0 literals
  (bit-equal on macOS arm64 and Linux x86_64); corpus pins + 327 MUSAN files; gate aligned to PROTOCOL §1.
- Validation vs MFA under rules::apply: starts 90.7 % clean / 86.9 % music (raw 59.0 / 56.2); ends 97.2 / 92.9
  (raw 93.6 / 88.9). Word limits cap starts at 91.2 % clean (8.5 % of MFA starts lie before the midpoint cut).
Next step: owner uploads archive/sp8c/train/upload/ to finisher-editor/finisher-boundary-v1 (steps in the final
  report); then set both rows to `published` (files[].url at the HF commit, training.published, commitDate) and
  run check-model-pins/age; the shipping merge waits 7 days from that commit.
Blockers/questions:
- Publication: owner action (upload to Hugging Face).
- START_CORRECTOR is still Identity in fin-analyze; switching it to data/boundary-start-v1.bin (and bumping the
  analyzer version) is left for the lane: it needs the `pkg` handle checked end to end and fin-analyze tests.
- Task 23's clips.json `musicCopies` (owned by sp8c-f23a-refset) can now be filled from corpora.json's MUSAN list.
- Common Voice (uk/pt) owed by the owner: v1 trains without it; a v2 adds it (pipeline takes a new corpus as a
  manifest + prep + dump + MFA run, no code change).
Training-host caches (home-relative, for reuse): ~/.cache/finisher-train/{archives (LS, MUSAN), corpora
  (MFA wav+lab, manifests), dumps, mfa (models, refs), mfa-env (locked prefix), final (models, metrics)}; the
  tooling worktree's archive/sp8c/ holds the scripts and tools.md.
Last verification: cargo test -p fin-speech 132 passed / 1 ignored; clippy fin-speech + fin-analyze clean;
  cargo test -p fin-analyze 31 passed (model rows skipped); check-model-pins passes; check-model-age fails as
  expected (boundary rows unpublished; converted models 1 day old).
