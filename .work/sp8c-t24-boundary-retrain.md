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
- MFA install needs the owner's conda-forge exception (asked). Pins: MFA 3.4.4 pyhd8ed1ab_0 MIT, kaldi 5.5.1172
  cpu_h5f874f2_5, kalpy 0.10.5, openfst 1.8.4, baumwelch 0.3.11, ngram 1.3.17, pynini 2.1.7 (Apache/MIT), python 3.12.16,
  numpy 2.5.5, numba 0.68.1, scikit-learn 1.9.1, hdbscan 0.8.44, librosa 1.0.1, pysoundfile 0.14.0, praatio 6.2.2,
  kneed 0.9.0, sqlalchemy 2.1.9, sqlite 3.54.1, pyyaml 6.0.3, requests 2.34.2, rich 15.0.0, rich-click 1.9.9,
  tqdm 4.70.1, jinja2 3.1.6, huggingface_hub 2.4.0, postgresql 17.12, pgvector 0.8.6, pgvector-python 0.5.1;
  LGPL flags: psycopg2 2.9.13, ffmpeg 9.0.2 (lgpl build), libsndfile 1.2.2; sox 14.4.2 GPL-2.0 refused (excluded).
- Common Voice (uk/pt) owed by the owner: v1 trains without it, the card says so.
- Publication: the owner uploads to the finisher-editor HF org; rows stay pendingPublication until then.
Remote caches (training host, home-relative): ~/.cache/finisher-train/{archives,corpora,dumps,models}.
Last verification: check-model-pins/age tests 51/51; check-model-pins.mjs passes; boundary_model 3 fail (files missing).
