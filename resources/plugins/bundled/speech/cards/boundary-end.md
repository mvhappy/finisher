# Word-end correction candidate (`finisher/boundary-end`), v1

- **What:** The end corrector retrained for plan 8C Decision 24's pre-registered end-rule candidates (`corrector`, `corrector±10/20`). It ships in the package so Task 25 can score it; the analyzer uses it only if Task 25's selection picks a corrector rule for some language.
- **File:** `data/boundary-end-v1.bin`, 551,462 bytes, SHA-256 `d7d5cbdc848dfcae1f9e9d381dde200a48742344ae74c4164e18b8b15fb087b4`. Plan 8C Decision 25's `FINGBT1` format: 325 gradient-boosted trees of depth ≤ 6, base score -20.0 ms, feature set `fin-speech boundary features v1` (hash `0x7a3d2dc23d6b611a`, 56 features); evaluated by `fin_speech::boundary::gbt` in a fixed `f64` order, the same bits on every target.
- **Licence:** MIT, the Finisher project's own (`LICENSE`); trained by the project. The training data's attributions are below.
- **Publication:** published in the project's Hugging Face organisation, `finisher-editor/finisher-boundary-v1` at commit `d131b8048f7fb6acb4b81a05105fa8c057004084` (2026-11-28); its `models.lock.json` row is `trained`, `published`, with the file's URL pinned to that commit. As our own trained model it has no age rule (owner decision 2026-11-28); `check-model-age.mjs` checks its date, licence and file at that commit.
- **Status:** a candidate only: the analyzer does not read it, and the `endRules` param refuses the corrector rules until Task 25 selects one for some language (with a version bump).

## Training data (permissive only; plan 8C Decision 24)

| language | corpus (train split) | training words | speakers | validation words | speakers |
|---|---|---:|---:|---:|---:|
| en | LibriSpeech train-clean-100 + train-clean-360 | 180,044 | 1,049 (226 + 823) | 20,045 | 116 |
| de | MLS German train (Opus) | 89,664 | 157 | 9,891 | 17 |
| es | MLS Spanish train (Opus) | 89,932 | 77 | 10,029 | 9 |
| fr | MLS French train (Opus) | 90,931 | 125 | 10,119 | 14 |
| pt | MLS Portuguese train (Opus) | 90,934 | 37 | 3,057 | 4 |

- **LibriSpeech** (OpenSLR SLR12, released 2014-10-03; Vassil Panayotov, Guoguo Chen, Daniel Povey, Sanjeev Khudanpur), CC BY 4.0: `train-clean-100.tar.gz` SHA-256 `d4ddd1d5a6ab303066f14971d768ee43278a5f2a0aa43dc716b0e64ecbbbf6e2`, `train-clean-360.tar.gz` `146a56496217e96c14334a160df97fffedd6e0a04e66b9c5af0d40be3c792ecf`.
- **Multilingual LibriSpeech** (OpenSLR SLR94, the single post-paper release (arXiv 2012.03411), released 2020-12-20; Pratap et al.), CC BY 4.0, the Opus archives: German `e92083e2f85a2ace9ba5fe45015a265d3d18ee45701dd99de5c76bf5453ab454`, Spanish `3cabe3f3a4661df1ad4768cfa39c245c3479f5bc3dc76ccc16541d0c230007af`, French `29fbfcdbe5c70ea5bce31c550aaa78cb310c4aa2ae6a7dcc1fc07fe24267f7ed`, Portuguese `2763fbc2df15211014e6c117b9036d6f9b4e7bf87ca3f67df95885cc63a6eed9`.
- **MUSAN** music (OpenSLR SLR17 (arXiv 1510.08484), released 2015-10-28; David Snyder, Guoguo Chen and Daniel Povey), CC BY 4.0 corpus, `musan.tar.gz` `86d1061c7e15b5c9e906777685c519701df51bfde3001e1070dcc9ffac955ee1`; only the 327 music files whose own LICENSE entry is public domain or CC BY (listed with their credits in `cards/boundary-start.md` and in `testdata/speech-gate/corpora.json`), mixed under 40 % of the utterances at a seeded 0–20 dB SNR.
- **Not used:** Common Voice. Its terms were accepted on 2026-11-27, but v1 is trained without it by the owner's choice, so Ukrainian has no training data in v1 (the features are language-independent); a v2 adds Common Voice uk and pt. No NC, ND or SA file, no TTS clip, no owner recording and no human label trained it.
- **Selection:** speakers keyed by SHA-256 and split speaker-disjoint (10 % validation); utterances taken round-robin over speakers up to the word budget; the speakers of Task 23's drawn reference clips excluded (both corpora's train splits are speaker-disjoint from their test splits anyway); utterances over 30 s left out.

## References and features

- **References:** Montreal Forced Aligner 3.4.4 (MIT) with acoustic models trained by the project, one per language, on these same utterances over grapheme dictionaries (each word spelt as its aligner letters); no pretrained MFA model or dictionary. 99–100 % of utterances aligned per language. MFA references follow MFA's conventions, not human ones: the gate (Task 25) measures against the owner's labels.
- **Features:** computed by `fin-speech` itself (`boundary::features::extract` over wav2vec2-base-960h's logits and whisper's log-mel rows, the analyzer's own code path), so training and inference share one definition.
- **Objective:** the gate window's hit rate on ends (predicted − reference in [−125, +45] ms): XGBoost on the negative log-probability that the error lands in the window under 15 ms Gaussian noise (a convex surrogate), every language weighted equally, the tree count chosen by the validation hit rate.

## Validation (ends, speaker-disjoint, against MFA references)

Scored with `fin_speech::boundary::rules::apply`, the production rule (rounded, clamped to ±200 ms, kept inside the word's limits, never inverted):

| language | condition | words | raw CTC | corrected |
|---|---|---:|---:|---:|
| en | clean | 20,045 | 95.2 % | 98.8 % |
| en | music | 8,007 | 92.2 % | 96.5 % |
| de | clean | 9,891 | 93.4 % | 97.1 % |
| de | music | 3,640 | 88.6 % | 92.9 % |
| es | clean | 10,029 | 93.3 % | 96.8 % |
| es | music | 3,421 | 87.2 % | 90.9 % |
| fr | clean | 10,119 | 92.5 % | 95.4 % |
| fr | music | 3,763 | 86.4 % | 89.6 % |
| pt | clean | 3,057 | 88.6 % | 93.4 % |
| pt | music | 1,266 | 80.7 % | 85.9 % |
| all | clean | 53,141 | 93.6 % | 97.2 % |
| all | music | 20,097 | 88.9 % | 92.9 % |

Under the same limits the best reachable clean-end hit rate is 99.3 %.

## Training tools (archive only, never shipped)

- XGBoost 3.4.1 (`xgboost-cpu`, Apache-2.0), numpy 2.5.5 (BSD-3-Clause and others), scipy 1.18.1 (BSD-3-Clause) on Python 3.13.13, from PyPI; their wheels bundle GCC runtime libraries (GPL-3.0 with the GCC Runtime Library Exception).
- Montreal Forced Aligner from conda-forge under the owner's exception (2026-11-27, plan 8C Task 24): 156 packages pinned by exact version and build, each uploaded at least 7 days before use. Refused and left out: `sox` (GPL-2.0), `readline` and `ld_impl_linux-64` (GPL-3.0), `hicolor-icon-theme` (GPL-2.0), `graphviz` (drawing only).
- Licences in that environment: MIT (47), BSD-3-Clause (40), Apache-2.0 (16), LGPL-2.1-or-later (6), BSD-2-Clause (5), GPL-3.0-only WITH GCC-exception-3.1 (5), Python-2.0 (4), ISC (3), GPL-2.0-only OR FTL (3), LGPL-2.1-only (3), PSF-2.0 (3), OFL-1.1 (2), blessing (2), HPND (2), Zlib (2), bzip2-1.0.6 (1), LGPL-2.1-only or MPL-1.1 (1), Ubuntu-font-1.0 (1), LGPL-2.0-or-later (1), LGPL-2.0-only (1), IJG AND BSD-3-Clause AND Zlib (1), 0BSD (1), zlib-acknowledgement (1), X11 AND BSD-3-Clause (1), LicenseRef-Qhull (1), TCL (1), MPL-2.0 and MIT (1), LicenseRef-Public-Domain (1).
- Its copyleft-licensed packages, all LGPL, GPL with the GCC Runtime Library Exception, or dual-licensed and taken under the permissive option (FreeType's FTL, cairo's MPL-1.1); tooling only, as the owner ruled on #157: cairo 1.18.6, freetype 2.14.3, fribidi 1.0.18, graphite2 1.3.15, lame 4.0, libfreetype 2.14.3, libfreetype6 2.14.3, libgcc 16.2.0, libgfortran 16.2.0, libgfortran5 16.2.0, libglib 2.90.0, libgomp 16.2.0, libiconv 1.18, libnsl 2.0.1, libsndfile 1.2.2, libstdcxx 16.2.0, libxcrypt 4.4.38, mpg123 1.33.7, soxr 0.1.3, soxr-python 1.1.0.
- Its permissive packages: _openmp_mutex 4.5, _python_abi3_support 1.0, anyio 4.16.0, baumwelch 0.3.11, brotli 1.2.1, brotli-bin 1.2.1, bzip2 1.0.8, ca-certificates 2026.10.23, certifi 2026.10.23, cffi 2.1.1, charset-normalizer 3.5.2, click 8.5.1, cloudpickle 3.1.2, contourpy 1.4.0, cpython 3.12.16, cycler 0.12.1, decorator 5.3.1, filelock 4.2.12, font-ttf-dejavu-sans-mono 2.37, font-ttf-inconsolata 3.000, font-ttf-source-code-pro 2.038, font-ttf-ubuntu 0.83, fontconfig 2.18.4, fonts-conda-ecosystem 1, fonts-conda-forge 1, fonttools 4.67.0, fsspec 2026.9.0, h11 0.16.0, hdbscan 0.8.44, hf-xet 1.7.1, httpcore2 2.16.2, httpx2 2.16.2, huggingface_hub 2.4.0, icu 78.3, idna 3.20, jinja2 3.1.6, joblib 1.6.0, kaldi 5.5.1172, kalpy 0.10.5, kiwisolver 1.5.1, kneed 0.9.0, lazy-loader 0.6, lazy_loader 0.6, lcms2 2.20, lerc 4.3.0, libblas 3.11.0, libbrotlicommon 1.2.1, libbrotlidec 1.2.1, libbrotlienc 1.2.1, libcblas 3.11.0, libdeflate 1.26, libexpat 2.9.0, libffi 3.7.0, libflac 1.5.0, libharfbuzz 15.0.0, libjpeg-turbo 3.2.1, liblapack 3.11.0, liblapacke 3.11.0, liblzma 5.8.3, libogg 1.3.5, libopenblas 0.3.34, libopus 1.6.1, libpng 1.6.59, libpython 3.12.16, libraqm 0.11.0, librosa 1.0.1, libsqlite 3.54.1, libtiff 4.7.2, libuuid 2.42.4, libvorbis 1.3.7, libwebp-base 1.6.0, libxcb 1.17.0, libzlib 1.3.2, llvmlite 0.50.0, markdown-it-py 4.3.0, markupsafe 3.0.4, matplotlib-base 3.11.2, mdurl 0.1.2, msgpack-python 1.2.4, munkres 1.1.4, narwhals 2.29.0, ncurses 6.6, ngram 1.3.17, numba 0.68.1, numpy 2.5.5, openfst 1.8.4, openjpeg 2.5.4, openssl 3.6.5, packaging 26.3, pcre2 10.47, pgvector-python 0.5.1, pillow 13.0.0, pixman 0.46.4, platformdirs 4.14.7, pooch 1.9.0, praatio 6.2.2, pthread-stubs 0.4, pycparser 3.12, pygments 2.21.0, pynini 2.1.7, pyparsing 3.3.3, pysoundfile 0.14.0, python 3.12.16, python-dateutil 4.0.0, python-gil 3.12.16, python-tzdata 2026.6, python_abi 3.12, pyyaml 6.0.2, qhull 2020.2, requests 2.34.2, rich 15.0.0, rich-click 1.9.9, scikit-learn 1.9.1, scipy 1.18.0, sqlalchemy 2.1.9, sqlite 3.54.1, threadpoolctl 3.8.0, tk 8.6.13, tqdm 4.70.1, truststore 0.10.5, typing-extensions 4.16.0, typing_extensions 4.16.0, tzdata 2026e, unicodedata2 18.0.0, urllib3 2.8.0, xorg-libice 1.1.2, xorg-libsm 1.2.6, xorg-libx11 1.8.14, xorg-libxau 1.0.12, xorg-libxdmcp 1.1.5, xorg-libxext 1.3.7, xorg-libxrender 0.9.13, yaml 0.2.5, zlib-ng 2.3.3, zstd 1.5.7, montreal-forced-aligner 3.4.4.

The MUSAN music files are listed in `cards/boundary-start.md` (the same list).
