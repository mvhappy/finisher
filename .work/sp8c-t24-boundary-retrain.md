# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status: failing tests committed (missing data/*.bin); corpora downloading on t3code; dump/train/convert tooling in progress.
Next step: dump binary + XGBoost training + FINGBT1 conversion under archive/sp8c/train/ (t3code worktree sp8c-t24-train).
Blockers/questions:
- MFA install: conda-forge needs the owner's SlowShield exception (asked by the lane); no MFA until then.
- Publication + lock row kind (`trained`, pendingPublication): owner decision (asked by the lane).
- Common Voice (uk/pt) owed by the owner: v1 trains without it, card says so.
Remote caches (t3code): ~/.cache/finisher-train/{archives,corpora}.
Last verification: cargo test -p fin-speech --test boundary_model: 3 fail (model files missing), as intended.
