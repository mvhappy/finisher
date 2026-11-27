# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status:
- Committed: failing boundary_model.rs tests; `trained` lock rows in check-model-pins/age; corpus pins (LS 100/360,
  MLS opus x4, MUSAN) + 327 filtered MUSAN files, gate aligned to PROTOCOL §1; plan records the conda-forge exception.
- Tooling (archive/sp8c/train/, untracked): dump, prep, select, refs, train (XGBoost on a sigma^2-scaled
  window surrogate), convert (FINGBT1), mfa-lock/mfa-run/mfa-align (+ mfa-train.yaml stage subsets).
- Dumps complete for de/es/fr/pt/en (train ~90k words per language, en ~180k; ~40 % with music; val ~10k).
- MFA env: 156 packages, exact pins, each >= 7 days, GPL-only ones left out (sox, readline, ld_impl, hicolor,
  graphviz); MFA 3.4.4 trains our own grapheme models. pt trained; de/es training; then full-corpus alignment.
- Pilot (pt refs only): start model hits 95.8 % clean / 87.1 % music vs raw 53.7 % (tiny val, 4 speakers).
Next step: finish MFA (train + align all five), train start + end on all refs, convert, apply-check, cards, lock rows.
Blockers/questions:
- Common Voice (uk/pt) owed by the owner: v1 trains without it, the card says so.
- Publication: the owner uploads to the finisher-editor HF org; rows stay pendingPublication until then.
Remote caches (training host, home-relative): ~/.cache/finisher-train/{archives,corpora,dumps,models}.
Last verification: check-model-pins/age tests 51/51; check-model-pins.mjs passes; boundary_model 3 fail (files missing).
