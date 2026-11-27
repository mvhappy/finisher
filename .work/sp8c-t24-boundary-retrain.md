# sp8c-t24-boundary-retrain

Goal: 8C Task 24 (#816): MFA references, retrained boundary start model (+ end candidate), cards, boundary_model.rs tests.
Status:
- Failing tests committed (data/*.bin missing). `trained` lock row kind in check-model-pins/age committed (owner-approved).
- Training tooling in archive/sp8c/train/ (untracked): dump (fin-speech features, wav2vec2 logits, music mixing),
  prep (wav + .lab + grapheme dict for MFA), select (speaker-disjoint subsets), refs (TextGrid -> refs.tsv),
  train (XGBoost, convex surrogate of the gate window, tree count by val hit rate), convert (FINGBT1).
  Smoke-tested end to end on synthetic references.
- Corpora: LS train-clean-100/360, MLS de/es/fr/pt opus, MUSAN downloading; pt and es prepared; pt clean dumps running.
Next step: MUSAN licence filter + list; prepare de/fr/en; dumps (clean + music share 0.4, 0-20 dB); MFA once allowed.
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
