# Word-start correction (`finisher/boundary-start`), v1

- **What:** Moves each aligned word's start from the raw CTC frame boundary (wav2vec2-base-960h, Viterbi word spans in `fin-speech`) by a learned offset in milliseconds. Starts always take it (plan 8C Decision 24).
- **File:** `data/boundary-start-v1.bin`, 417,476 bytes, SHA-256 `76a1909214d1c5f32ce3e3d932d548405dbb35119fcd684b01831de849f28851`. Plan 8C Decision 25's `FINGBT1` format: 250 gradient-boosted trees of depth ≤ 6, base score -80.0 ms, feature set `fin-speech boundary features v1` (hash `0x7a3d2dc23d6b611a`, 56 features); evaluated by `fin_speech::boundary::gbt` in a fixed `f64` order, the same bits on every target.
- **Licence:** MIT, the Finisher project's own (`LICENSE`); trained by the project. The training data's attributions are below.
- **Publication:** published in the project's Hugging Face organisation, `finisher-editor/finisher-boundary-v1` at commit `d131b8048f7fb6acb4b81a05105fa8c057004084` (2026-11-28); its `models.lock.json` row is `trained`, `published`, with the file's URL pinned to that commit. As our own trained model it has no age rule (owner decision 2026-11-28); `check-model-age.mjs` checks its date, licence and file at that commit.
- **Status:** in use: the analyzer corrects every aligned word's start with it (`fin_analyze::speech::START_CORRECTOR`, analyzer version `0.2.0+s5`). It is read under the job's `pkg` handle (the installed package folder) before any input is read or output written, and it is required: a missing, unreadable or invalid file fails the job as `ANALYSIS_FAILED {stage: boundary, reason: corrector}`. Transcripts name it `finisher/boundary-start` in `models.corrector`. No language is offered yet (`appliesTo.languages` is empty until Task 25's gate), and the package stays off by default until then.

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
- **MUSAN** music (OpenSLR SLR17 (arXiv 1510.08484), released 2015-10-28; David Snyder, Guoguo Chen and Daniel Povey), CC BY 4.0 corpus, `musan.tar.gz` `86d1061c7e15b5c9e906777685c519701df51bfde3001e1070dcc9ffac955ee1`; only the 327 music files whose own LICENSE entry is public domain or CC BY (listed below with their credits and in `testdata/speech-gate/corpora.json`), mixed under 40 % of the utterances at a seeded 0–20 dB SNR.
- **Not used:** Common Voice. Its terms were accepted on 2026-11-27, but v1 is trained without it by the owner's choice, so Ukrainian has no training data in v1 (the features are language-independent); a v2 adds Common Voice uk and pt. No NC, ND or SA file, no TTS clip, no owner recording and no human label trained it.
- **Selection:** speakers keyed by SHA-256 and split speaker-disjoint (10 % validation); utterances taken round-robin over speakers up to the word budget; the speakers of Task 23's drawn reference clips excluded (both corpora's train splits are speaker-disjoint from their test splits anyway); utterances over 30 s left out.

## References and features

- **References:** Montreal Forced Aligner 3.4.4 (MIT) with acoustic models trained by the project, one per language, on these same utterances over grapheme dictionaries (each word spelt as its aligner letters); no pretrained MFA model or dictionary. 99–100 % of utterances aligned per language. MFA references follow MFA's conventions, not human ones: the gate (Task 25) measures against the owner's labels.
- **Features:** computed by `fin-speech` itself (`boundary::features::extract` over wav2vec2-base-960h's logits and whisper's log-mel rows, the analyzer's own code path), so training and inference share one definition.
- **Objective:** the gate window's hit rate on starts (predicted − reference in [−125, +45] ms): XGBoost on the negative log-probability that the error lands in the window under 15 ms Gaussian noise (a convex surrogate), every language weighted equally, the tree count chosen by the validation hit rate.

## Validation (starts, speaker-disjoint, against MFA references)

Scored with `fin_speech::boundary::rules::apply`, the production rule (rounded, clamped to ±200 ms, kept inside the word's limits, never inverted):

| language | condition | words | raw CTC | corrected |
|---|---|---:|---:|---:|
| en | clean | 20,045 | 56.3 % | 90.6 % |
| en | music | 8,007 | 54.4 % | 88.8 % |
| de | clean | 9,891 | 59.9 % | 92.0 % |
| de | music | 3,640 | 57.2 % | 88.2 % |
| es | clean | 10,029 | 68.4 % | 94.9 % |
| es | music | 3,421 | 66.1 % | 90.2 % |
| fr | clean | 10,119 | 55.8 % | 86.6 % |
| fr | music | 3,763 | 53.2 % | 80.8 % |
| pt | clean | 3,057 | 54.1 % | 87.4 % |
| pt | music | 1,266 | 47.7 % | 80.6 % |
| all | clean | 53,141 | 59.0 % | 90.7 % |
| all | music | 20,097 | 56.2 % | 86.9 % |

The limits cap starts: `Limits::for_word` stops a start at the midpoint of the pause to the previous word, and in connected speech MFA puts 8.5 % of clean starts earlier than that cut, so no start offset can reach more than 91.2 % of clean starts here.

## Training tools (archive only, never shipped)

- XGBoost 3.4.1 (`xgboost-cpu`, Apache-2.0), numpy 2.5.5 (BSD-3-Clause and others), scipy 1.18.1 (BSD-3-Clause) on Python 3.13.13, from PyPI; their wheels bundle GCC runtime libraries (GPL-3.0 with the GCC Runtime Library Exception).
- Montreal Forced Aligner from conda-forge under the owner's exception (2026-11-27, plan 8C Task 24): 156 packages pinned by exact version and build, each uploaded at least 7 days before use. Refused and left out: `sox` (GPL-2.0), `readline` and `ld_impl_linux-64` (GPL-3.0), `hicolor-icon-theme` (GPL-2.0), `graphviz` (drawing only).
- Licences in that environment: MIT (47), BSD-3-Clause (40), Apache-2.0 (16), LGPL-2.1-or-later (6), BSD-2-Clause (5), GPL-3.0-only WITH GCC-exception-3.1 (5), Python-2.0 (4), ISC (3), GPL-2.0-only OR FTL (3), LGPL-2.1-only (3), PSF-2.0 (3), OFL-1.1 (2), blessing (2), HPND (2), Zlib (2), bzip2-1.0.6 (1), LGPL-2.1-only or MPL-1.1 (1), Ubuntu-font-1.0 (1), LGPL-2.0-or-later (1), LGPL-2.0-only (1), IJG AND BSD-3-Clause AND Zlib (1), 0BSD (1), zlib-acknowledgement (1), X11 AND BSD-3-Clause (1), LicenseRef-Qhull (1), TCL (1), MPL-2.0 and MIT (1), LicenseRef-Public-Domain (1).
- Its copyleft-licensed packages, all LGPL, GPL with the GCC Runtime Library Exception, or dual-licensed and taken under the permissive option (FreeType's FTL, cairo's MPL-1.1); tooling only, as the owner ruled on #157: cairo 1.18.6, freetype 2.14.3, fribidi 1.0.18, graphite2 1.3.15, lame 4.0, libfreetype 2.14.3, libfreetype6 2.14.3, libgcc 16.2.0, libgfortran 16.2.0, libgfortran5 16.2.0, libglib 2.90.0, libgomp 16.2.0, libiconv 1.18, libnsl 2.0.1, libsndfile 1.2.2, libstdcxx 16.2.0, libxcrypt 4.4.38, mpg123 1.33.7, soxr 0.1.3, soxr-python 1.1.0.
- Its permissive packages: _openmp_mutex 4.5, _python_abi3_support 1.0, anyio 4.16.0, baumwelch 0.3.11, brotli 1.2.1, brotli-bin 1.2.1, bzip2 1.0.8, ca-certificates 2026.10.23, certifi 2026.10.23, cffi 2.1.1, charset-normalizer 3.5.2, click 8.5.1, cloudpickle 3.1.2, contourpy 1.4.0, cpython 3.12.16, cycler 0.12.1, decorator 5.3.1, filelock 4.2.12, font-ttf-dejavu-sans-mono 2.37, font-ttf-inconsolata 3.000, font-ttf-source-code-pro 2.038, font-ttf-ubuntu 0.83, fontconfig 2.18.4, fonts-conda-ecosystem 1, fonts-conda-forge 1, fonttools 4.67.0, fsspec 2026.9.0, h11 0.16.0, hdbscan 0.8.44, hf-xet 1.7.1, httpcore2 2.16.2, httpx2 2.16.2, huggingface_hub 2.4.0, icu 78.3, idna 3.20, jinja2 3.1.6, joblib 1.6.0, kaldi 5.5.1172, kalpy 0.10.5, kiwisolver 1.5.1, kneed 0.9.0, lazy-loader 0.6, lazy_loader 0.6, lcms2 2.20, lerc 4.3.0, libblas 3.11.0, libbrotlicommon 1.2.1, libbrotlidec 1.2.1, libbrotlienc 1.2.1, libcblas 3.11.0, libdeflate 1.26, libexpat 2.9.0, libffi 3.7.0, libflac 1.5.0, libharfbuzz 15.0.0, libjpeg-turbo 3.2.1, liblapack 3.11.0, liblapacke 3.11.0, liblzma 5.8.3, libogg 1.3.5, libopenblas 0.3.34, libopus 1.6.1, libpng 1.6.59, libpython 3.12.16, libraqm 0.11.0, librosa 1.0.1, libsqlite 3.54.1, libtiff 4.7.2, libuuid 2.42.4, libvorbis 1.3.7, libwebp-base 1.6.0, libxcb 1.17.0, libzlib 1.3.2, llvmlite 0.50.0, markdown-it-py 4.3.0, markupsafe 3.0.4, matplotlib-base 3.11.2, mdurl 0.1.2, msgpack-python 1.2.4, munkres 1.1.4, narwhals 2.29.0, ncurses 6.6, ngram 1.3.17, numba 0.68.1, numpy 2.5.5, openfst 1.8.4, openjpeg 2.5.4, openssl 3.6.5, packaging 26.3, pcre2 10.47, pgvector-python 0.5.1, pillow 13.0.0, pixman 0.46.4, platformdirs 4.14.7, pooch 1.9.0, praatio 6.2.2, pthread-stubs 0.4, pycparser 3.12, pygments 2.21.0, pynini 2.1.7, pyparsing 3.3.3, pysoundfile 0.14.0, python 3.12.16, python-dateutil 4.0.0, python-gil 3.12.16, python-tzdata 2026.6, python_abi 3.12, pyyaml 6.0.2, qhull 2020.2, requests 2.34.2, rich 15.0.0, rich-click 1.9.9, scikit-learn 1.9.1, scipy 1.18.0, sqlalchemy 2.1.9, sqlite 3.54.1, threadpoolctl 3.8.0, tk 8.6.13, tqdm 4.70.1, truststore 0.10.5, typing-extensions 4.16.0, typing_extensions 4.16.0, tzdata 2026e, unicodedata2 18.0.0, urllib3 2.8.0, xorg-libice 1.1.2, xorg-libsm 1.2.6, xorg-libx11 1.8.14, xorg-libxau 1.0.12, xorg-libxdmcp 1.1.5, xorg-libxext 1.3.7, xorg-libxrender 0.9.13, yaml 0.2.5, zlib-ng 2.3.3, zstd 1.5.7, montreal-forced-aligner 3.4.4.

## The MUSAN music files used

Credits as each file's MUSAN LICENSE entry gives them (title, work and artist, composer and performer); the source is that entry's link, or for `music/rfm` the directory's own (Kevin MacLeod, incompetech.com).

| file | licence | credit | source |
|---|---|---|---|
| `music/fma-western-art/music-fma-wa-0000.wav` | PD | Muzio Clementi's Sonatina No. 1 in C Major by Aaron Dunn | http://freemusicarchive.org/music/Aaron_Dunn/Muzio_Clementis_Sonatina_No_1_in_C_Major |
| `music/fma-western-art/music-fma-wa-0001.wav` | PD | Muzio Clementi's Sonatina No. 1 in C Major by Aaron Dunn | http://freemusicarchive.org/music/Aaron_Dunn/Muzio_Clementis_Sonatina_No_1_in_C_Major |
| `music/fma-western-art/music-fma-wa-0002.wav` | PD | Muzio Clementi's Sonatina No. 1 in C Major by Aaron Dunn | http://freemusicarchive.org/music/Aaron_Dunn/Muzio_Clementis_Sonatina_No_1_in_C_Major |
| `music/fma-western-art/music-fma-wa-0029.wav` | PD | Mozart's Piano Sonata in B-flat Major by Brendan Kinsella; Mozart's Sonata No. 13 in B-flat Major by Brendan Kinsella | http://freemusicarchive.org/music/Brendan_Kinsella/Mozarts_Piano_Sonata_in_B-flat_Major/ |
| `music/fma-western-art/music-fma-wa-0030.wav` | PD | Mozart's Piano Sonata in B-flat Major by Brendan Kinsella; Mozart's Sonata No. 13 in B-flat Major by Brendan Kinsella | http://freemusicarchive.org/music/Brendan_Kinsella/Mozarts_Piano_Sonata_in_B-flat_Major/ |
| `music/fma-western-art/music-fma-wa-0031.wav` | PD | Mozart's Piano Sonata in B-flat Major by Brendan Kinsella; Mozart's Sonata No. 13 in B-flat Major by Brendan Kinsella | http://freemusicarchive.org/music/Brendan_Kinsella/Mozarts_Piano_Sonata_in_B-flat_Major/ |
| `music/fma-western-art/music-fma-wa-0032.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0033.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0034.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0035.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0036.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0037.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0038.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0039.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0040.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0041.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0042.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0043.wav` | PD | Beethoven's Sonata No. 1 In F Minor by Daniel Veesey; Beethoven's Sonata No. 11 in B Flat Major by Daniel Veesey; Beethoven's Sonata No. 13 in E Flat Major by Daniel Veesey | http://freemusicarchive.org/music/Daniel_Veesey/ |
| `music/fma-western-art/music-fma-wa-0044.wav` | CC-BY | wcfsymphony In Concert by Jason Weinberger & wcfsymphony | http://freemusicarchive.org/music/Jason_Weinberger__the_WCFSO/Jason_Weinberger__the_Waterloo-Cedar_Falls_Symphony_Orchestra/ |
| `music/fma-western-art/music-fma-wa-0045.wav` | CC-BY | wcfsymphony In Concert by Jason Weinberger & wcfsymphony | http://freemusicarchive.org/music/Jason_Weinberger__the_WCFSO/Jason_Weinberger__the_Waterloo-Cedar_Falls_Symphony_Orchestra/ |
| `music/fma-western-art/music-fma-wa-0046.wav` | CC-BY | wcfsymphony In Concert by Jason Weinberger & wcfsymphony | http://freemusicarchive.org/music/Jason_Weinberger__the_WCFSO/Jason_Weinberger__the_Waterloo-Cedar_Falls_Symphony_Orchestra/ |
| `music/fma-western-art/music-fma-wa-0055.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0056.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0057.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0058.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0059.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0060.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0061.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0062.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0063.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0064.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0065.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0066.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0067.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0068.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0069.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0070.wav` | CC-BY | Classical Sampler by Kevin MacLeod | http://freemusicarchive.org/music/Kevin_MacLeod/Classical_Sampler |
| `music/fma-western-art/music-fma-wa-0072.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0073.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0074.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0075.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0076.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0077.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0078.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0079.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0080.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0081.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0082.wav` | PD | Mussorgsky's Pictures at an Exhibition by Skidmore College Orchestra | http://freemusicarchive.org/music/Skidmore_College_Orchestra/Mussorgskys_Pictures_at_an_Exhibition/ |
| `music/fma-western-art/music-fma-wa-0083.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0084.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0085.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0086.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0087.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0088.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0089.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0090.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0091.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma-western-art/music-fma-wa-0092.wav` | CC-BY-3.0 | Stabat Mater - Domenico Scarlatti by The Tudor Consort | http://freemusicarchive.org/music/The_Tudor_Consort/Stabat_Mater_-_Domenico_Scarlatti |
| `music/fma/music-fma-0000.wav` | CC-BY | “Electrifying Landscape” (by Airglow); Memory Bank by Airglow | http://freemusicarchive.org/music/Airglow/Memory_Bank |
| `music/fma/music-fma-0001.wav` | CC-BY | “Blueshift” (by Airglow); Memory Bank by Airglow | http://freemusicarchive.org/music/Airglow/Memory_Bank |
| `music/fma/music-fma-0002.wav` | CC-BY | “Far Apart” (by Airglow); Memory Bank by Airglow | http://freemusicarchive.org/music/Airglow/Memory_Bank |
| `music/fma/music-fma-0003.wav` | CC-BY | “Lisa” (by Airglow); Memory Bank by Airglow | http://freemusicarchive.org/music/Airglow/Memory_Bank |
| `music/fma/music-fma-0004.wav` | CC-BY | “Cepheid Disk” (by Airglow); Memory Bank by Airglow | http://freemusicarchive.org/music/Airglow/Memory_Bank |
| `music/fma/music-fma-0005.wav` | CC-BY | Memory Bank by Airglow | http://freemusicarchive.org/music/Airglow/Memory_Bank |
| `music/fma/music-fma-0006.wav` | CC-BY | “A Young Griffin Boyle In Drag” (by Alec's Band); Alec's band by Alec's Band | http://freemusicarchive.org/music/Alecs_Band/none_given_1794 |
| `music/fma/music-fma-0007.wav` | CC-BY | “Young Adult Friction” (by Alec's Band); Alec's band by Alec's Band | http://freemusicarchive.org/music/Alecs_Band/none_given_1794 |
| `music/fma/music-fma-0008.wav` | CC-BY | “Well Water” (by Alec's Band); Alec's band by Alec's Band | http://freemusicarchive.org/music/Alecs_Band/none_given_1794 |
| `music/fma/music-fma-0009.wav` | CC-BY | Alec's band by Alec's Band | http://freemusicarchive.org/music/Alecs_Band/none_given_1794 |
| `music/fma/music-fma-0010.wav` | CC-BY-3.0 | Stormy Blues by Arne Huseby; Warm Duck Shuffle by Arne Huseby | http://freemusicarchive.org/music/arnebhus/arnebhus_-_Singles/ |
| `music/fma/music-fma-0011.wav` | CC-BY-3.0 | Stormy Blues by Arne Huseby; Warm Duck Shuffle by Arne Huseby | http://freemusicarchive.org/music/arnebhus/arnebhus_-_Singles/ |
| `music/fma/music-fma-0012.wav` | CC-BY-3.0 | “Every Damn Day People” (by BrokeMC); Seeing Things by BrokeMC | http://freemusicarchive.org/music/BrokeMC/Seeing_Things |
| `music/fma/music-fma-0013.wav` | CC-BY-3.0 | “The Discovery” (by BrokeMC); Seeing Things by BrokeMC | http://freemusicarchive.org/music/BrokeMC/Seeing_Things |
| `music/fma/music-fma-0014.wav` | CC-BY-3.0 | “Follow That” (by BrokeMC); Seeing Things by BrokeMC | http://freemusicarchive.org/music/BrokeMC/Seeing_Things |
| `music/fma/music-fma-0015.wav` | CC-BY-3.0 | Seeing Things by BrokeMC | http://freemusicarchive.org/music/BrokeMC/Seeing_Things |
| `music/fma/music-fma-0016.wav` | CC-BY-3.0 | “Dust In my Attic” (by BrokeMC); Seeing Things by BrokeMC | http://freemusicarchive.org/music/BrokeMC/Seeing_Things |
| `music/fma/music-fma-0017.wav` | CC-BY | “It's Not Hard to Get Lost” (by Bryan Mathys); Wild Heart by Bryan Mathys | http://freemusicarchive.org/music/Bryan_Mathys/Wild_Heart |
| `music/fma/music-fma-0018.wav` | CC-BY | “Wild Heart” (by Bryan Mathys); Wild Heart by Bryan Mathys | http://freemusicarchive.org/music/Bryan_Mathys/Wild_Heart |
| `music/fma/music-fma-0019.wav` | CC-BY | “Hard Miles” (by Bryan Mathys); Wild Heart by Bryan Mathys | http://freemusicarchive.org/music/Bryan_Mathys/Wild_Heart |
| `music/fma/music-fma-0020.wav` | CC-BY | Wild Heart by Bryan Mathys | http://freemusicarchive.org/music/Bryan_Mathys/Wild_Heart |
| `music/fma/music-fma-0029.wav` | CC-BY | “Higekitekina (悲劇的な)” (by Fabian Measures); Emotion Music by Fabian Measures | http://freemusicarchive.org/music/Fabian_Measures/Emotion_Music |
| `music/fma/music-fma-0030.wav` | CC-BY | “Melody of The Strings” (by Fabian Measures); Emotion Music by Fabian Measures | http://freemusicarchive.org/music/Fabian_Measures/Emotion_Music |
| `music/fma/music-fma-0031.wav` | CC-BY | “Subtle Library” (by Fabian Measures); Emotion Music by Fabian Measures | http://freemusicarchive.org/music/Fabian_Measures/Emotion_Music |
| `music/fma/music-fma-0032.wav` | CC-BY | Emotion Music by Fabian Measures | http://freemusicarchive.org/music/Fabian_Measures/Emotion_Music |
| `music/fma/music-fma-0033.wav` | CC-BY | “Hanami (花見)” (by Fabian Measures); Emotion Music by Fabian Measures | http://freemusicarchive.org/music/Fabian_Measures/Emotion_Music |
| `music/fma/music-fma-0034.wav` | CC-BY | “The Titular Jam” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0035.wav` | CC-BY | “.May Again” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0036.wav` | CC-BY | “Modulative” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0037.wav` | CC-BY | baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0038.wav` | CC-BY | “Spiderman works for US postal” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0039.wav` | CC-BY | “Dookage Storm” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0040.wav` | CC-BY | “Brush the sCrufF off” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0041.wav` | CC-BY | “Fox News Encounters logistics” (by Factory Sounds); baby boys' summer by Factory Sounds | http://freemusicarchive.org/music/Factory_Sounds/baby_boys_summer_1411 |
| `music/fma/music-fma-0042.wav` | CC-BY | “Dark Thoughts (Prod. Joel Johnston)” (by Hi-Rez); Lost Time by Hi-Rez | http://freemusicarchive.org/music/Hi-Rez/Lost_Time |
| `music/fma/music-fma-0043.wav` | CC-BY | “Throw It Up Ft. BDG (Prod. Joel Johnston)” (by Hi-Rez); Lost Time by Hi-Rez | http://freemusicarchive.org/music/Hi-Rez/Lost_Time |
| `music/fma/music-fma-0044.wav` | CC-BY | “The Remedy (Prod. Joel Johnston)” (by Hi-Rez); Lost Time by Hi-Rez | http://freemusicarchive.org/music/Hi-Rez/Lost_Time |
| `music/fma/music-fma-0045.wav` | CC-BY | “Race With Time (Prod. Joel Johnston)” (by Hi-Rez); Lost Time by Hi-Rez | http://freemusicarchive.org/music/Hi-Rez/Lost_Time |
| `music/fma/music-fma-0046.wav` | CC-BY | “Better Place (Prod. by Instinctz Beats)” (by Hi-Rez); Lost Time by Hi-Rez | http://freemusicarchive.org/music/Hi-Rez/Lost_Time |
| `music/fma/music-fma-0047.wav` | CC-BY | Lost Time by Hi-Rez | http://freemusicarchive.org/music/Hi-Rez/Lost_Time |
| `music/fma/music-fma-0058.wav` | CC-BY-3.0 | “ACOUSTIC BLUES” (by Jason Shaw); Audionautix: Acoustic by Jason Shaw | http://audionautix.com/index |
| `music/fma/music-fma-0059.wav` | CC-BY-3.0 | “HOEDOWN” (by Jason Shaw); Audionautix: Acoustic by Jason Shaw | http://audionautix.com/index |
| `music/fma/music-fma-0060.wav` | CC-BY-3.0 | “WORDS” (by Jason Shaw); Audionautix: Acoustic by Jason Shaw | http://audionautix.com/index |
| `music/fma/music-fma-0061.wav` | CC-BY-3.0 | Audionautix: Acoustic by Jason Shaw | http://audionautix.com/index |
| `music/fma/music-fma-0067.wav` | CC-BY | “The Pawnbroker's Stepdaughter” (by Josh Woodward); Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0068.wav` | CC-BY | “Shower Scene (Instrumental Version)” (by Josh Woodward); Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0069.wav` | CC-BY | “Thanks For Coming” (by Josh Woodward); Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0070.wav` | CC-BY | Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0071.wav` | CC-BY | “Cherry” (by Josh Woodward); Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0072.wav` | CC-BY | “Can't Take Our Love Away” (by Josh Woodward); Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0073.wav` | CC-BY | “Big Disco Ball (Instrumental Version)” (by Josh Woodward); Crawford Street by Josh Woodward | http://freemusicarchive.org/music/Josh_Woodward/Crawford_Street |
| `music/fma/music-fma-0074.wav` | CC-BY | “I Insist (J. Glaze Remix)” (by Kellee Maize & J. Glaze Productions); The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0075.wav` | CC-BY | “Mad Humans (J. Glaze Remix)” (by Kellee Maize & J. Glaze Productions); The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0076.wav` | CC-BY | “Big Plans (J. Glaze Remix)” (by Kellee Maize & J. Glaze Productions); The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0077.wav` | CC-BY | “Catch Me (J. Glaze Remix)” (by Kellee Maize & J. Glaze Productions); The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0078.wav` | CC-BY | “Owl Time (J. Glaze and Udachi Remix)” (by Kellee Maize & J. Glaze & Udachi); The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0079.wav` | CC-BY | “Fact Is Remix (J. Glaze and Udachi Remix)” (by Kellee Maize & J. Glaze & Udachi); The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0080.wav` | CC-BY | The Remixes by Kellee Maize | http://freemusicarchive.org/music/Kellee_Maize/The_Remixes |
| `music/fma/music-fma-0081.wav` | CC-BY | “Fields of Phosphene” (by Kelly Latimore); Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0082.wav` | CC-BY | “Armitage” (by Kelly Latimore); Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0083.wav` | CC-BY | “No More Solos” (by Kelly Latimore); Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0084.wav` | CC-BY | “Tuning” (by Kelly Latimore); Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0085.wav` | CC-BY | “Useful and Useless” (by Kelly Latimore); Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0086.wav` | CC-BY | Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0087.wav` | CC-BY | “Snacilep Gnivid ot Edo” (by Kelly Latimore); Prelude by Kelly Latimore | http://freemusicarchive.org/music/Kelly_Latimore/Prelude |
| `music/fma/music-fma-0097.wav` | CC-BY-4.0 | "Tiny Robot Armies” (by Quiet Music for Tiny Robots) | http://freemusicarchive.org/music/Quiet_Music_for_Tiny_Robots/The_February_Album |
| `music/fma/music-fma-0098.wav` | CC-BY-4.0 | “No Tears, No Rust” (by Quiet Music for Tiny Robots) | http://freemusicarchive.org/music/Quiet_Music_for_Tiny_Robots/The_February_Album |
| `music/fma/music-fma-0099.wav` | CC-BY-4.0 | “You Were My Robot Lover” (by Quiet Music for Tiny Robots) | http://freemusicarchive.org/music/Quiet_Music_for_Tiny_Robots/The_February_Album |
| `music/fma/music-fma-0100.wav` | CC-BY-4.0 | “Quiet” (by Quiet Music for Tiny Robots) | http://freemusicarchive.org/music/Quiet_Music_for_Tiny_Robots/The_February_Album |
| `music/fma/music-fma-0101.wav` | CC-BY | “Ants” (by Rolemusic); Pop Singles Compilation 2014 by Rolemusic | http://freemusicarchive.org/music/Rolemusic/Pop_Singles_Compilation_2014 |
| `music/fma/music-fma-0102.wav` | CC-BY | “Python” (by Rolemusic); Pop Singles Compilation 2014 by Rolemusic | http://freemusicarchive.org/music/Rolemusic/Pop_Singles_Compilation_2014 |
| `music/fma/music-fma-0103.wav` | CC-BY | Pop Singles Compilation 2014 by Rolemusic | http://freemusicarchive.org/music/Rolemusic/Pop_Singles_Compilation_2014 |
| `music/fma/music-fma-0112.wav` | CC-BY-3.0 | Holly And The Ivy by Three Jolly Rogues | (none in its LICENSE entry) |
| `music/fma/music-fma-0113.wav` | CC-BY | “Yup” (by Tricky Diesel); Give Me a Beat by Tricky Diesel | http://freemusicarchive.org/music/Tricky_Diesel/Give_Me_a_Beat |
| `music/fma/music-fma-0114.wav` | CC-BY | “Freestyle Joint” (by Tricky Diesel); Give Me a Beat by Tricky Diesel | http://freemusicarchive.org/music/Tricky_Diesel/Give_Me_a_Beat |
| `music/fma/music-fma-0115.wav` | CC-BY | “My Love” (by Tricky Diesel); Give Me a Beat by Tricky Diesel | http://freemusicarchive.org/music/Tricky_Diesel/Give_Me_a_Beat |
| `music/fma/music-fma-0116.wav` | CC-BY | Give Me a Beat by Tricky Diesel | http://freemusicarchive.org/music/Tricky_Diesel/Give_Me_a_Beat |
| `music/fma/music-fma-0117.wav` | CC-BY | “Heat” (by Tricky Diesel); Give Me a Beat by Tricky Diesel | http://freemusicarchive.org/music/Tricky_Diesel/Give_Me_a_Beat |
| `music/fma/music-fma-0118.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/fma/music-fma-0119.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/fma/music-fma-0120.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/fma/music-fma-0121.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/fma/music-fma-0122.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/fma/music-fma-0123.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/fma/music-fma-0124.wav` | PD | Live At Blues Alley by U.S. Army Blues | http://freemusicarchive.org/music/US_Army_Blues/Live_At_Blues_Alley/ |
| `music/hd-classical/music-hd-0023.wav` | PD | Slavonic, String Quartet No. 10, 1st Mvt. - classic Antonín Dvořák; Composer:Antonín Dvořák; Performer:Musopen String Quartet; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=5 |
| `music/hd-classical/music-hd-0024.wav` | PD | Slavonic, String Quartet No. 10, 2nd Mvt. - elegant, sublime, Dvořák; Composer:Antonín Dvořák; Performer:Musopen String Quartet; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=5 |
| `music/hd-classical/music-hd-0025.wav` | PD | Slavonic, String Quartet No. 10, 3rd Mvt. - passionate, emotional; Composer:Antonín Dvořák; Performer:Musopen String Quartet; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=5 |
| `music/hd-classical/music-hd-0026.wav` | PD | Slavonic, String Quartet No. 10, 4th Mvt. (Finale) - Antonín Dvořák; Composer:Antonín Dvořák; Performer:Musopen String Quartet; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=5 |
| `music/hd-classical/music-hd-0027.wav` | PD | Brahms' Last Symphony: Symphony No. 4 in E Minor, Op. 98, 1st; Composer:Johannes Brahms; Performer:Czech National Symphony Orchestra; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=3 |
| `music/hd-classical/music-hd-0028.wav` | PD | Brahms' Last Symphony: Symphony No. 4 in E Minor, Op. 98, 2nd Mvt; Composer:Johannes Brahms; Performer:Czech National Symphony Orchestra; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=3 |
| `music/hd-classical/music-hd-0029.wav` | PD | Brahms' Last Symphony: Symphony No. 4 in E Minor, Op. 98, 3rd Mvt; Composer:Johannes Brahms; Performer:Czech National Symphony Orchestra; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=3 |
| `music/hd-classical/music-hd-0030.wav` | PD | Brahms' Last Symphony: Symphony No. 4 in E Minor, Op. 98, 4th Mvt; Composer:Johannes Brahms; Performer:Czech National Symphony Orchestra; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=3 |
| `music/hd-classical/music-hd-0034.wav` | PD | String Quartet In D, Op. 645, H 363, Lark - Joseph Haydn; Composer:Joseph Haydn; Performer:Musopen String Quartet; Source: Musopen | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=5 |
| `music/hd-classical/music-hd-0039.wav` | CC-BY-3.0 | Gymnopedie No. 1; Performer: Kevin MacLoad; Source: Kevin MacLoad; Composer: Erik Satie | http://www.hdclassicalmusic.com/listen/?id_song=512 |
| `music/hd-classical/music-hd-0040.wav` | PD | Aufzug - Entry Dance from "The Fairy Queen" (Henry Purcell); Composer:Henry Purcell; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=149 |
| `music/hd-classical/music-hd-0041.wav` | PD | Browning - Elway Bevin; Composer:Elway Bevin; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/listen/?id_song=570 |
| `music/hd-classical/music-hd-0042.wav` | PD | Hornpipe from the Faerie Queene - Purcell; Composer:Henry Purcell; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=149 |
| `music/hd-classical/music-hd-0043.wav` | PD | O' Rosetta - Claudio Monteverdi; Composer:Claudio Monteverdi; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/listen/?id_song=577 |
| `music/hd-classical/music-hd-0044.wav` | PD | Composer:Peter Philips; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/listen/?id_song=578 |
| `music/hd-classical/music-hd-0045.wav` | PD | What If I Never Speed - John Dowland; Composer:John Dowland; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/listen/?id_song=586 |
| `music/hd-classical/music-hd-0046.wav` | PD | Ich will dir mein herze, St Matthew Passion - Bach (Guitar); Composer:Johann Sebastian Bach; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=149 |
| `music/hd-classical/music-hd-0047.wav` | PD | Blute nur, St. Matthew Passion - Bach (Guitar); Composer:Johann Sebastian Bach; Performer:Jon Sayles; Source: Jon Sayles | http://www.hdclassicalmusic.com/browse/?by=performer&id_performer=149 |
| `music/hd-classical/music-hd-0052.wav` | PD | Composer:Johann Sebastian Bach; Performer:Shelley Katz; Source: Musopen | http://www.hdclassicalmusic.com/listen/?id_song=6 |
| `music/jamendo/music-jamendo-0042.wav` | CC-BY-3.0 | infradrums; by Bod | https://www.jamendo.com/en/list/a85814/male-magnetics |
| `music/jamendo/music-jamendo-0043.wav` | CC-BY-3.0 | komodovegan; by Bod | https://www.jamendo.com/en/list/a85814/male-magnetics |
| `music/jamendo/music-jamendo-0044.wav` | CC-BY-3.0 | lensflares; by Bod | https://www.jamendo.com/en/list/a85814/male-magnetics |
| `music/jamendo/music-jamendo-0045.wav` | CC-BY-3.0 | morphium drill; by Bod | https://www.jamendo.com/en/list/a85814/male-magnetics |
| `music/jamendo/music-jamendo-0046.wav` | CC-BY-3.0 | optical spasm; by Bod | https://www.jamendo.com/en/list/a85814/male-magnetics |
| `music/jamendo/music-jamendo-0101.wav` | CC-BY-3.0 | DIRECTO AL SOL | https://www.jamendo.com/en/list/a137608/directo-al-sol |
| `music/jamendo/music-jamendo-0102.wav` | CC-BY-3.0 | EL HOMBRE FELIZ | https://www.jamendo.com/en/list/a137608/directo-al-sol |
| `music/jamendo/music-jamendo-0103.wav` | CC-BY-3.0 | EN SILENCO | https://www.jamendo.com/en/list/a137608/directo-al-sol |
| `music/jamendo/music-jamendo-0104.wav` | CC-BY-3.0 | ESPERAR | https://www.jamendo.com/en/list/a137608/directo-al-sol |
| `music/jamendo/music-jamendo-0105.wav` | CC-BY-3.0 | MACANUDO | https://www.jamendo.com/en/list/a137608/directo-al-sol |
| `music/jamendo/music-jamendo-0106.wav` | CC-BY-3.0 | COMO UN ARBOL VIEJO | https://www.jamendo.com/en/list/a137608/directo-al-sol |
| `music/jamendo/music-jamendo-0119.wav` | CC-BY-3.0 | LatashanLee | https://www.jamendo.com/en/list/a77214/latashanlee |
| `music/jamendo/music-jamendo-0136.wav` | CC-BY-3.0 | Deeper For You | https://www.jamendo.com/en/list/a144705/what-is-love |
| `music/jamendo/music-jamendo-0137.wav` | CC-BY-3.0 | Lets Start Again | https://www.jamendo.com/en/list/a144705/what-is-love |
| `music/jamendo/music-jamendo-0138.wav` | CC-BY-3.0 | Madly, Deeply | https://www.jamendo.com/en/list/a144705/what-is-love |
| `music/jamendo/music-jamendo-0139.wav` | CC-BY-3.0 | One Day | https://www.jamendo.com/en/list/a144705/what-is-love |
| `music/jamendo/music-jamendo-0140.wav` | CC-BY-3.0 | Open | https://www.jamendo.com/en/list/a144705/what-is-love |
| `music/jamendo/music-jamendo-0141.wav` | CC-BY-3.0 | What Is Love | https://www.jamendo.com/en/list/a144705/what-is-love |
| `music/rfm/music-rfm-0000.wav` | CC-BY-3.0 | "8bit Dungeon Boss" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0001.wav` | CC-BY-3.0 | "Airport Lounge" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0002.wav` | CC-BY-3.0 | "Aitech" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0003.wav` | CC-BY-3.0 | "Ambler" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0004.wav` | CC-BY-3.0 | "As I Figure" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0005.wav` | CC-BY-3.0 | "Babylon" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0006.wav` | CC-BY-3.0 | "Backed Vibes" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0007.wav` | CC-BY-3.0 | "Basement Floor" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0008.wav` | CC-BY-3.0 | "Bass Vibes" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0009.wav` | CC-BY-3.0 | "Bass Walker" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0010.wav` | CC-BY-3.0 | "Beach Bum" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0011.wav` | CC-BY-3.0 | "Bet You Can ver 2" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0012.wav` | CC-BY-3.0 | "Big Rock" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0013.wav` | CC-BY-3.0 | "Blipotron" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0014.wav` | CC-BY-3.0 | "Blue Scorpion" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0015.wav` | CC-BY-3.0 | "Breakdown" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0016.wav` | CC-BY-3.0 | "Broken Reality" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0017.wav` | CC-BY-3.0 | "Cephalopod" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0018.wav` | CC-BY-3.0 | "Chipper Doodle" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0019.wav` | CC-BY-3.0 | "Cipher2" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0020.wav` | CC-BY-3.0 | "Club Diver" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0021.wav` | CC-BY-3.0 | "Cold Funk" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0022.wav` | CC-BY-3.0 | "Cool Blast" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0023.wav` | CC-BY-3.0 | "Cool Hard Facts" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0024.wav` | CC-BY-3.0 | "Cool Vibes" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0025.wav` | CC-BY-3.0 | "Corncob" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0026.wav` | CC-BY-3.0 | "Covert Affair" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0027.wav` | CC-BY-3.0 | "Cut and Dry" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0028.wav` | CC-BY-3.0 | "Cut and Run" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0029.wav` | CC-BY-3.0 | "Cut Trance" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0030.wav` | CC-BY-3.0 | "Dance Monster" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0031.wav` | CC-BY-3.0 | "Dances and Dames" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0032.wav` | CC-BY-3.0 | "DD Groove" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0033.wav` | CC-BY-3.0 | "Dead Drop" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0034.wav` | CC-BY-3.0 | "Deliberate Thought" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0035.wav` | CC-BY-3.0 | "Dirt Rhodes" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0036.wav` | CC-BY-3.0 | "Dispersion Relation" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0037.wav` | CC-BY-3.0 | "Double O" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0038.wav` | CC-BY-3.0 | "EDM Detection Mode" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0039.wav` | CC-BY-3.0 | "Eighties Action" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0040.wav` | CC-BY-3.0 | "Electrodoodle" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0041.wav` | CC-BY-3.0 | "Electro Sketch" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0042.wav` | CC-BY-3.0 | "El Magicia" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0043.wav` | CC-BY-3.0 | "Exhilarate" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0044.wav` | CC-BY-3.0 | "Exit the Premises" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0045.wav` | CC-BY-3.0 | "Faster Does It" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0046.wav` | CC-BY-3.0 | "Feelin Good" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0047.wav` | CC-BY-3.0 | "Future Cha Cha" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0048.wav` | CC-BY-3.0 | "Gearhead" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0049.wav` | CC-BY-3.0 | "George Street Shuffle" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0050.wav` | CC-BY-3.0 | "Go Cart" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0051.wav` | CC-BY-3.0 | "Groove Grove" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0052.wav` | CC-BY-3.0 | "Half Bit" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0053.wav` | CC-BY-3.0 | "Happy Bee" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0054.wav` | CC-BY-3.0 | "Hep Cats" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0055.wav` | CC-BY-3.0 | "Highlight Reel" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0056.wav` | CC-BY-3.0 | "Hot Swing" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0057.wav` | CC-BY-3.0 | "How it Begins" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0058.wav` | CC-BY-3.0 | "Hustle" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0059.wav` | CC-BY-3.0 | "Hypnothis" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0060.wav` | CC-BY-3.0 | "Ice Flow" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0061.wav` | CC-BY-3.0 | "I Feel You" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0062.wav` | CC-BY-3.0 | "I Knew a Guy" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0063.wav` | CC-BY-3.0 | "Iron Bacon" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0064.wav` | CC-BY-3.0 | "Itty Bitty 8 Bit" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0065.wav` | CC-BY-3.0 | "Jaunty Gumption" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0066.wav` | CC-BY-3.0 | "Kick Shock" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0067.wav` | CC-BY-3.0 | "Killing Time" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0068.wav` | CC-BY-3.0 | "Klockworx" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0069.wav` | CC-BY-3.0 | "Kool Kats" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0070.wav` | CC-BY-3.0 | "Last Kiss Goodnight" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0071.wav` | CC-BY-3.0 | "Latin Industries" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0072.wav` | CC-BY-3.0 | "Level Up" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0073.wav` | CC-BY-3.0 | "Lightless Dawn" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0074.wav` | CC-BY-3.0 | "Local Forecast" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0075.wav` | CC-BY-3.0 | "Long Stroll" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0076.wav` | CC-BY-3.0 | "Long Time Coming" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0077.wav` | CC-BY-3.0 | "Malt Shop Bop" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0078.wav` | CC-BY-3.0 | "Matt's Blues" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0079.wav` | CC-BY-3.0 | "Mellowtron" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0080.wav` | CC-BY-3.0 | "Mining by Moonlight" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0081.wav` | CC-BY-3.0 | "Misuse" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0082.wav` | CC-BY-3.0 | "Motherlode" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0083.wav` | CC-BY-3.0 | "Motivator" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0084.wav` | CC-BY-3.0 | "Move Forward" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0085.wav` | CC-BY-3.0 | "MTA" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0086.wav` | CC-BY-3.0 | "Neolith" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0087.wav` | CC-BY-3.0 | "Neo Western" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0088.wav` | CC-BY-3.0 | "New Friendly" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0089.wav` | CC-BY-3.0 | "Nile's Blues" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0090.wav` | CC-BY-3.0 | "No Good Layabout" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0091.wav` | CC-BY-3.0 | "One Sly Move" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0092.wav` | CC-BY-3.0 | "On the Ground" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0093.wav` | CC-BY-3.0 | "Opportunity Walks" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0094.wav` | CC-BY-3.0 | "Ouroboros" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0095.wav` | CC-BY-3.0 | "Pamgaea" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0096.wav` | CC-BY-3.0 | "Phat Sketch" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0097.wav` | CC-BY-3.0 | "Pilot Error" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0098.wav` | CC-BY-3.0 | "Pinball Spring" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0099.wav` | CC-BY-3.0 | "Porch Blues" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0100.wav` | CC-BY-3.0 | "Presenterator" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0101.wav` | CC-BY-3.0 | "Pump Sting" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0102.wav` | CC-BY-3.0 | "Pure Attitude" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0103.wav` | CC-BY-3.0 | "Raw" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0104.wav` | CC-BY-3.0 | "Ready Aim Fire" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0105.wav` | CC-BY-3.0 | "Reformat" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0106.wav` | CC-BY-3.0 | "RetroFuture Clean" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0107.wav` | CC-BY-3.0 | "Rhinoceros" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0108.wav` | CC-BY-3.0 | "Riptide" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0109.wav` | CC-BY-3.0 | "Rocket" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0110.wav` | CC-BY-3.0 | "Rock on Chicago" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0111.wav` | CC-BY-3.0 | "Rock Over London" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0112.wav` | CC-BY-3.0 | "Rollin at 5" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0113.wav` | CC-BY-3.0 | "Sax Rock and Roll" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0114.wav` | CC-BY-3.0 | "Secrets of the Schoolyard" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0115.wav` | CC-BY-3.0 | "Severe Tire Damage" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0116.wav` | CC-BY-3.0 | "Shiny Tech2" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0117.wav` | CC-BY-3.0 | "Show Your Moves" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0118.wav` | CC-BY-3.0 | "Sidewalk Shade" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0119.wav` | CC-BY-3.0 | "Silly Fun" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0120.wav` | CC-BY-3.0 | "Slow Burn" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0121.wav` | CC-BY-3.0 | "Sock Hop" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0122.wav` | CC-BY-3.0 | "Space Fighter Loop" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0123.wav` | CC-BY-3.0 | "Spacial Harvest" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0124.wav` | CC-BY-3.0 | "Summon the Rawk" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0125.wav` | CC-BY-3.0 | "Sunflower Dance Party" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0126.wav` | CC-BY-3.0 | "Super Friendly" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0127.wav` | CC-BY-3.0 | "Surf Inspector" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0128.wav` | CC-BY-3.0 | "Sweeter Vermouth" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0129.wav` | CC-BY-3.0 | "Take the Lead" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0130.wav` | CC-BY-3.0 | "Tech Talk" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0131.wav` | CC-BY-3.0 | "Theme for Harold var 3" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0132.wav` | CC-BY-3.0 | "The Way Out" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0133.wav` | CC-BY-3.0 | "Thinking Out Loud" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0134.wav` | CC-BY-3.0 | "Tranquility" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0135.wav` | CC-BY-3.0 | "Trips It" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0136.wav` | CC-BY-3.0 | "Twisted" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0137.wav` | CC-BY-3.0 | "Ultralounge" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0138.wav` | CC-BY-3.0 | "Unwritten Return" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0139.wav` | CC-BY-3.0 | "Vegas Glitz" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0140.wav` | CC-BY-3.0 | "Vibe Ace" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0141.wav` | CC-BY-3.0 | "Video Dungeon Crawl" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0142.wav` | CC-BY-3.0 | "Wah Game Loop" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0143.wav` | CC-BY-3.0 | "Welcome to the Show" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0144.wav` | CC-BY-3.0 | "Whiskey on the Mississippi" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0145.wav` | CC-BY-3.0 | "Winter Reflections" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
| `music/rfm/music-rfm-0146.wav` | CC-BY-3.0 | "Zap Beat" (by Kevin MacLeod) | http://incompetech.com/music/royalty-free/index.html?genre=Blues |
