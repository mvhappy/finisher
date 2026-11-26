# Model conversion (8C)

`convert.py` makes the fp32 ONNX files that `@finisher/speech` runs from the models' upstream
releases, so anyone can reproduce a shipped file (plan 8C, Task 1, owner questions 3 (c) and
9 (a)). It is **tooling**: never shipped, never run by the product, and the repository's only
Python. The product never downloads anything from here; it fetches the published files by the
SHA-256 pinned in the speech package's `models.lock.json` (staged in
`resources/plugins/staged/speech/` until the package lands).

| Model | Upstream (pinned commit) | Source | Licence | Output set |
|---|---|---|---|---|
| `parakeet-tdt-0.6b-v2` | `nvidia/parakeet-tdt-0.6b-v2` @ `ae9ad070…` (`.nemo`) | converted (NeMo export) | CC-BY-4.0 | `encoder.onnx`, `encoder.onnx.data`, `decoder_joint.onnx`, `tokenizer.vocab`, `model_config.yaml` |
| `wav2vec2-base-960h` | `facebook/wav2vec2-base-960h` @ `22aad52d…` (safetensors) | converted (`torch.onnx`) | Apache-2.0 | `model.onnx`, `vocab.json`, `config.json`, `preprocessor_config.json` |
| `whisper-large-v3-turbo` | `openai/whisper-large-v3-turbo` @ `41f01f3f…` (fp16 safetensors) | converted (`torch.onnx`, own KV-cache decoder) | MIT | `encoder.onnx`, `encoder.onnx.data`, `decoder.onnx` and the tokenizer files unchanged (`vocab.json`, `added_tokens.json`, `merges.txt`, `special_tokens_map.json`, `tokenizer_config.json`, `generation_config.json`, `config.json`, `preprocessor_config.json`) |
| `silero-vad` | `snakers4/silero-vad` @ `5cd79456…` (tag v6.2.3), `src/silero_vad/data/silero_vad.onnx` | upstream ONNX, unchanged (I/O recorded, one window run) | MIT | `silero_vad.onnx` |

Every upstream file is fetched from its commit-pinned URL and refused unless its size and
SHA-256 equal the values pinned in `convert.py` (`MODELS`), read from the Hugging Face tree API
and the GitHub contents API on 2026-11-16 (LFS ids for the weights, git blob ids for the rest).
A download lands in `<file>.part` (resumed with a `Range` request) and is renamed to its name
only after its size and SHA-256 match, so a name in the upstream cache is always a verified file;
a `.part` that fails the check is deleted.

## Graphs

Fixed in the script: fp32 everywhere (whisper's fp16 weights are widened exactly), opset 17,
constant folding on, seed 0, one PyTorch thread. wav2vec2 and whisper go through the TorchScript
exporter (`torch.onnx.export`, `dynamo=False`); Parakeet through NeMo's own `ASRModel.export`,
which makes its own `torch.onnx` call (the opset and constant folding are passed to it).
`export.exporter` names which, and `graphs[<graph>].producer` is each saved graph's own
`producer_name` and `producer_version`. A graph
whose initializers exceed 2 GiB keeps them in **one** external-data file `<graph>.data` beside
it, referenced by that relative name inside the graph (ONNX Runtime resolves it from the
graph's directory). Each export is run once in ONNX Runtime (CPU, 4 intra-op threads,
sequential) against the PyTorch module on a seeded input. `conversion.json`'s `selfCheck` records,
per output, the largest absolute difference (`maxAbsDiff`), the reference's largest magnitude
(`maxAbsRef`) and the `limit`; **the run fails** above it: 1e-3 for logits, encoder outputs and
LSTM states, 1e-2 for whisper's cross-attention keys and values (32 encoder layers deep). Shapes
are asserted too (Parakeet's joint width is the vocabulary + blank + one per duration).
Silero's upstream graph is opened in ONNX Runtime and run on one 576-sample window (64 of
context + 512), failing the run on an error or an out-of-range probability. `graphs` is ONNX
Runtime's own `[name, type, shape]` of every input and output of every session, not prose;
`meta` carries what the graphs cannot say (feature layout, joint layout, decoding notes).
Parakeet's `durations`, `maxSymbolsPerStep`, `encoderFrameMs` (window stride × subsampling)
and `melBins` are read from the `.nemo`'s own config.

- **Parakeet-TDT** (NeMo's own export, `ASRModel.export`): `encoder.onnx`
  `audio_signal f32 [B, 128, T]` (log-mel, **128 bins**, NeMo `per_feature` normalisation; see
  `model_config.yaml`'s `preprocessor`) + `length` → `outputs f32 [B, 1024, ⌈T/8⌉]` (80 ms
  frames) + `encoded_lengths`; `decoder_joint.onnx` `encoder_outputs [B, 1024, 1]`, `targets
  [B, 1]` (the previous token; blank = 1024 to start), `target_length`, `input_states_1/2
  [2, B, 640]` → `outputs [B, 1, 1, 1030]` **raw logits** (`joint.log_softmax = False`):
  indices 0–1024 are the 1,024 tokens and blank, 1025–1029 the durations 0–4; plus the new
  LSTM states. This is the joint callback of plan Task 10 (`tdt::greedy`). `tokenizer.vocab`
  and `model_config.yaml` are the `.nemo`'s own files, unchanged.
- **wav2vec2-base-960h**: `model.onnx` `input_values f32 [1, S]` (16 kHz mono,
  zero-mean unit-variance per input as `preprocessor_config.json` says) → `logits f32 [1, F,
  32]`, 50 frames a second, over `vocab.json` (blank = `<pad>` = 0).
- **whisper large-v3-turbo**: `encoder.onnx` `input_features f32 [1, 128, 3000]` → `cross_k`,
  `cross_v f32 [4, 1, 1500, 1280]` (every decoder layer's cross-attention keys and values,
  computed once per 30 s chunk); `decoder.onnx` `tokens i64 [1, n]`, `self_k`, `self_v f32 [4,
  1, P, 1280]` (the cache; P = 0 to start), `cross_k`, `cross_v` → `logits f32 [1, n, 51866]`,
  `new_self_k`, `new_self_v [4, 1, P + n, 1280]`. Greedy decoding with a forced language
  feeds `<|startoftranscript|> <|lang|> <|transcribe|> <|notimestamps|>` (50258, …, 50360,
  50364) once, then one token at a time, applying `generation_config.json`'s `suppress_tokens`
  at every step and its `begin_suppress_tokens` at the first generated step (the graph returns
  raw logits). The decoder is our own module over transformers'
  weights (`convert.py`, `Decoder`); the check compares it with transformers' own forward.

`conversion.json` (`schema: 3`; beside the set, not part of it) records every upstream file with URL,
SHA-256 and size, the script's path, commit, `dirty` (`null` when git could not say) and SHA-256, the SHA-256 of
`convert_records.py` (its digests and store) and of the lock, every tool
version, the export settings, each graph's inputs and outputs, the self-check, and every
output's name, SHA-256 and size, and the model's id **by its form** (plan 8C Decision 10), never
by its file count: a converted model is a `files` set (`form: "files"`, `set: {sha256, bytes}`),
whose id is the **set digest**, the SHA-256 of the canonical JSON `[{"bytes":…,"name":…,"sha256":…}]`
sorted by name (keys sorted, no whitespace), even for a set of one file; Silero is an upstream
single-file model in the `url` form (`form: "url"`, `file: {name, sha256, bytes}`), whose id is
that file's own SHA-256. `convert_test.py` pins the digest on fixed vectors (two files of
`"0"*64` / 7 bytes `a.onnx` and `"1"*64` / 5 bytes `b.bin` → `7ca58a9e…22bf0`; the first alone →
`67c923c6…45c12`), for cross-checking `fin_plugin_api::validate::models::set_digest`.

## Running it

Linux x86_64, Python 3.12, [uv](https://docs.astral.sh/uv/) 0.13, about 12 GB of free memory
for the largest export (whisper or Parakeet; the script waits for `--min-free-gib`, default 9,
before each export and runs each model in its own process) and about 25 GB of disk.

```sh
uv --no-config venv --python 3.12 ~/models-cache/venv-8c
VIRTUAL_ENV=~/models-cache/venv-8c uv --no-config pip sync --require-hashes --torch-backend cpu \
  scripts/models/convert/requirements.lock
~/models-cache/venv-8c/bin/python -I scripts/models/convert/convert.py all \
  --upstream ~/models-cache/upstream --out ~/models-cache/out [--store <model store>]
```

`--store DIR` installs each model as `DIR/<sha256>/` (its id above) holding only its files at their
names and `model.json` (`{id, sha256, bytes, files, licence, attribution, provenance, source,
plugin: "@finisher/speech", fetchedAt}`), files 0444 in a 0555 directory: the layout of each
model directory in `<server-data>/plugins/models/` (Decision 10). The full `conversion.json`
goes into `DIR/.provenance/<sha256>.json`, **inside** `DIR`, so such a store is not a Task 13
model store: never point finisherd's model manager at it (it owns `.tmp-*` and every other entry
of its own directory); copy the `<sha256>/` directories out instead.
Installing again replaces a set over its read-only modes. Point `FIN_MODELS_DIR` at such a store
for the ONNX tests.

`convert.py` loads `convert_records.py` (digests, `conversion.json`'s script and tool fields, each
graph's producer, the store) from its own directory. The plumbing (verified downloads, HTTP 416,
self-check limits, the digest by form, the read-only store, the stand-ins) has offline tests: `~/models-cache/venv-8c/bin/python -I
scripts/models/convert/convert_test.py`.

## The lock

`requirements.lock` pins every package, transitive ones included, with SHA-256 hashes;
`uv pip sync --require-hashes` installs exactly it. It is compiled from `requirements.in`
with packages released at least 7 days earlier, PyTorch from the CPU-only wheel index (so no
`nvidia-*` or `triton` wheel can enter), `excludes.txt` removing three packages (two for their
licence, one that cannot load with the overrides) and `overrides.txt` lifting two of NeMo's caps
for security fixes ("Security overrides" below):

```sh
cd scripts/models/convert
uv --no-config pip compile requirements.in --excludes excludes.txt --overrides overrides.txt --python-version 3.12 \
  --python-platform x86_64-unknown-linux-gnu --torch-backend cpu --generate-hashes \
  --exclude-newer 2026-11-08T00:00:00Z -o requirements.lock
```

`--no-config` keeps a machine's own index settings out, so the lock resolves against public
PyPI and download.pytorch.org. `node scripts/check-dep-age.mjs` (and `check-pypi-age.mjs` on
its own) checks every pinned file against PyPI: each `--hash` must match one of the release's
files (`digests.sha256`), the release is dated by the **latest** upload among the pinned files,
and a yanked release or pinned file fails. Its cache (`pypi-age-cache.json` under `CARGO_TARGET_DIR`, else the user cache dir; see
`scripts/cache-root.mjs`) is trusted for
6 hours per release, so a later yank is seen on the next run after that. A `+cpu` build is the one exception to the hash match
(its wheels are on download.pytorch.org, not PyPI): it is dated by its public release's latest
upload and fails if that release is yanked. A missing lock fails; option lines (`-e`,
`--find-links`) are reported as not checked.

**Excluded:** `soxr` (LGPL-2.1-or-later, with the libsoxr it bundles) and `soundfile` (BSD-3-Clause,
but its wheels bundle libsndfile, LGPL-2.1-or-later). They decode and resample audio, which
the export never does. lhotse and NeMo import `soundfile` when they load, so `convert.py`
gives each an inert stand-in module that raises on any call (`stand_in_excluded_modules`).
`nv-one-logger-pytorch-lightning-integration` (NeMo's training telemetry for Lightning) is
excluded too, as the next section says.

## Security overrides

nemo-toolkit 3.0.0 is the newest release and pins `hydra-core<=1.3.2` and `lightning<=2.4.0`,
and lightning 2.4.0 pins `fsspec<2026`; all three had HIGH advisories (#458). `overrides.txt`
replaces NeMo's ranges, and `requirements.in` sets a floor for fsspec, which the lifted
lightning allows:

| Package | Was | Now | Advisories fixed |
|---|---|---|---|
| `fsspec` | 2025.12.0 | 2026.7.0 (floor 2026.6.0; `datasets` caps it at 2026.7.0) | GHSA-27vj-qcqg-25rc / PYSEC-2026-4217 |
| `hydra-core` | 1.3.2 | 1.3.8 (override `>=1.3.6,<1.4`) | GHSA-2cp2-2r3c-7p7r, GHSA-c3wx-c55w-pxjq |
| `lightning` | 2.4.0 | 2.6.6 (override `>=2.6.6,<2.7`) | GHSA-qqmf-gpg7-g8gw / PYSEC-2026-3624 |
| `packaging` | 24.2 | 26.3 | none: lightning 2.4.0's `packaging<25` cap went with it |

Why this is safe for the export: the conversion loads Parakeet's `.nemo` with
`ASRModel.restore_from` and exports it with NeMo's own `export`; it never trains, logs, builds a
Lightning `Trainer` or reads a Hydra config from the command line. Lightning 2.6 breaks two of
NeMo's **load-time** imports, both outside that path, and `convert.py` stands in for them
(`stand_in_for_nemo`): OneLogger's Lightning integration 2.3.1 (the newest) fails at import
(its `Trainer.save_checkpoint` override no longer matches lightning's signature), so it is
excluded and NeMo gets a `TimeEventCallback` that does nothing; and lightning 2.6 dropped
`NeptuneLogger`, which NeMo's `exp_manager` imports, so a placeholder that refuses to be built
takes its place. `convert_test.py` loads NeMo with both. Checked on 2026-11-25 by exporting
Parakeet and wav2vec2 under the previous lock and this one: the same set digests (`159b8f84…`,
`290e8b26…`) and the same self-check differences (#458).

PYSEC-2026-3972 (lightning `load_from_checkpoint`, insecure deserialization; OSV lists it as
affecting up to 2.6.0) does not reach the export either way: nothing calls Lightning's checkpoint
loading. The only checkpoint read is the `.nemo`, fetched from its commit-pinned URL and refused
unless its size and SHA-256 equal the pins; NeMo reads its weights with `torch.load` at torch's
default `weights_only=True`.

Drop the overrides, the floor and the stand-ins when a NeMo release accepts these versions.

## Licences

Policy (plan 8C Task 1, for unshipped tooling; AGENTS.md's ban covers shipped code): every
package's licence is read and listed; a copyleft-only or proprietary package is refused; a
dual-licensed one is taken under its permissive option and recorded. Read 2026-11-16 from each
installed package's metadata (`License-Expression`, `License`, classifiers) and, where those
were empty or vague, its licence file; the four packages the security overrides changed were
read again from their new versions' metadata on 2026-11-25.

Points to note:
- **MPL-2.0** (`certifi`; `tqdm`, MPL-2.0 AND MIT): weak, file-level copyleft. It is on the
  repository's own allow-list for shipped crates (`deny.toml`), so it is accepted here. Both
  are hard dependencies of the stack (requests, NeMo).
- **text-unidecode** (Artistic-1.0 OR GPL-2.0-or-later): taken under **Artistic-1.0**.
- **Copyleft libraries bundled in wheels, one rule:** a package is refused when the copyleft
  library *is* its function, and kept when the library is a compiler runtime it was built
  against. So `soundfile` is excluded: it is a binding whose whole job is the libsndfile it
  bundles (LGPL-2.1-or-later), and `soxr` likewise for libsoxr. The `numpy` and `scipy` wheels
  are kept although they bundle libgfortran (GPL-3.0-or-later WITH GCC-exception-3.1) and
  **libquadmath (LGPL-2.1-or-later)**, as are `scikit-learn`, `sentencepiece` and `torch`,
  which bundle libgomp (GPL-3.0-or-later WITH GCC-exception-3.1): these are GCC's dynamically
  linked runtime libraries, not what the packages do, every NumPy-based stack carries them on
  Linux, and nothing of them reaches an output file. Recorded for the owner.
- **torch** is BSD-3-Clause (its own `LICENSE`); the wheel's `License-Expression` (Apache-2.0
  AND Apache-2.0 WITH LLVM-exception AND BSD-2-Clause AND BSD-3-Clause AND BSL-1.0 AND MIT)
  also covers the third-party components it bundles (its `third_party/` licence files).
- **cuda-bindings** is a hard Linux dependency of nemo-toolkit 3.0.0. Read from the 13.5.0
  wheel's own metadata on 2026-11-16: `License-Expression: Apache-2.0`, and its `LICENSE` is the
  Apache License 2.0 text (the licence was checked for this version, as older releases had a
  different one). It brings
  no `nvidia-*` wheel and is unused on the CPU.
- **optimum** is not used: the plan names it, but the exports need only `torch.onnx` and NeMo's
  own export, so it is not in the lock.

| Package | Version | Licence (SPDX) | Note |
|---|---|---|---|
| `absl-py` | 2.5.1 | Apache-2.0 |  |
| `aiohappyeyeballs` | 2.7.1 | PSF-2.0 |  |
| `aiohttp` | 3.14.5 | Apache-2.0 AND MIT |  |
| `aiosignal` | 1.4.0 | Apache-2.0 |  |
| `aistore` | 2.1.0 | MIT |  |
| `annotated-doc` | 0.0.5 | MIT |  |
| `annotated-types` | 0.8.0 | MIT |  |
| `antlr4-python3-runtime` | 4.9.3 | BSD-3-Clause |  |
| `anyio` | 4.16.0 | MIT |  |
| `attrs` | 26.1.0 | MIT |  |
| `audioread` | 3.1.0 | MIT |  |
| `braceexpand` | 0.1.7 | MIT |  |
| `certifi` | 2026.10.23 | MPL-2.0 | weak copyleft (file-level); MPL-2.0 is on the repository's own allow-list (`deny.toml`) |
| `charset-normalizer` | 3.5.2 | MIT |  |
| `click` | 8.5.1 | BSD-3-Clause |  |
| `cloudpickle` | 3.1.2 | BSD-3-Clause |  |
| `colorama` | 0.4.6 | BSD-3-Clause |  |
| `cuda-bindings` | 13.5.0 | Apache-2.0 | required by nemo-toolkit on Linux; licence read from the 13.5.0 wheel's metadata and `LICENSE`; pulls no `nvidia-*` wheel; unused on CPU |
| `cuda-pathfinder` | 1.8.6 | Apache-2.0 |  |
| `cwevals` | 0.0.1b1 | Apache-2.0 |  |
| `cytoolz` | 1.2.0 | BSD-3-Clause |  |
| `datasets` | 5.1.0 | Apache-2.0 |  |
| `decorator` | 5.3.1 | BSD-2-Clause |  |
| `dill` | 0.4.1 | BSD-3-Clause |  |
| `distro` | 1.9.0 | Apache-2.0 |  |
| `einops` | 0.8.2 | MIT |  |
| `filelock` | 4.2.9 | MIT |  |
| `flatbuffers` | 25.12.19 | Apache-2.0 |  |
| `frozenlist` | 1.8.0 | Apache-2.0 |  |
| `fsspec` | 2026.7.0 | BSD-3-Clause |  |
| `googleapis-common-protos` | 1.76.0 | Apache-2.0 |  |
| `grpcio` | 1.85.1 | Apache-2.0 |  |
| `h11` | 0.16.0 | MIT |  |
| `hf-xet` | 1.8.0 | Apache-2.0 |  |
| `httpcore` | 1.0.9 | BSD-3-Clause |  |
| `httpcore2` | 2.16.0 | BSD-3-Clause |  |
| `httpx` | 0.28.1 | BSD-3-Clause |  |
| `httpx2` | 2.16.0 | BSD-3-Clause |  |
| `huggingface_hub` | 2.4.0 | Apache-2.0 |  |
| `humanize` | 4.16.0 | MIT |  |
| `hydra-core` | 1.3.8 | MIT |  |
| `idna` | 3.20 | BSD-3-Clause |  |
| `indic_numtowords` | 1.1.0 | MIT |  |
| `intervaltree` | 3.2.1 | Apache-2.0 |  |
| `jinja2` | 3.1.6 | BSD-3-Clause |  |
| `joblib` | 1.6.0 | BSD-3-Clause |  |
| `kaldialign` | 0.12.0 | Apache-2.0 |  |
| `lazy-loader` | 0.6 | BSD-3-Clause |  |
| `lhotse` | 1.33.0 | Apache-2.0 |  |
| `librosa` | 1.0.0 | ISC |  |
| `lightning` | 2.6.6 | Apache-2.0 |  |
| `lightning-utilities` | 0.15.3 | Apache-2.0 |  |
| `llvmlite` | 0.50.0 | BSD-2-Clause AND Apache-2.0 WITH LLVM-exception |  |
| `lxml` | 6.1.3 | BSD-3-Clause |  |
| `markdown` | 3.11.3 | BSD-3-Clause |  |
| `markdown-it-py` | 4.2.0 | MIT |  |
| `markupsafe` | 3.0.4 | BSD-3-Clause |  |
| `mdurl` | 0.1.2 | MIT |  |
| `ml_dtypes` | 0.6.0 | Apache-2.0 |  |
| `more-itertools` | 11.2.1 | MIT |  |
| `mpmath` | 1.3.0 | BSD-3-Clause |  |
| `msgpack` | 1.2.4 | Apache-2.0 |  |
| `msgspec` | 0.22.0 | BSD-3-Clause |  |
| `multidict` | 7.2.1 | Apache-2.0 |  |
| `multiprocess` | 0.70.19 | BSD-3-Clause |  |
| `narwhals` | 2.28.0 | MIT |  |
| `nemo-toolkit` | 3.0.0 | Apache-2.0 | Parakeet's `.nemo` loader and its encoder / decoder+joint export |
| `networkx` | 3.7 | BSD-3-Clause |  |
| `numba` | 0.68.1 | BSD-2-Clause |  |
| `numpy` | 2.5.4 | BSD-3-Clause AND 0BSD AND MIT AND Zlib AND CC0-1.0 | wheel bundles OpenBLAS (BSD-3-Clause), libgfortran (GPL-3.0-or-later WITH GCC-exception-3.1) and libquadmath (LGPL-2.1-or-later) |
| `nv-one-logger-core` | 2.3.1 | Apache-2.0 |  |
| `nv-one-logger-training-telemetry` | 2.3.1 | Apache-2.0 |  |
| `omegaconf` | 2.3.0 | BSD-3-Clause |  |
| `onnx` | 1.23.2 | Apache-2.0 |  |
| `onnxruntime` | 1.31.1 | MIT | used only for the runtime check of each exported graph |
| `opentelemetry-api` | 1.45.2 | Apache-2.0 |  |
| `opentelemetry-exporter-http-transport` | 0.66b2 | Apache-2.0 |  |
| `opentelemetry-exporter-otlp-common` | 0.66b2 | Apache-2.0 |  |
| `opentelemetry-exporter-otlp-proto-common` | 1.45.2 | Apache-2.0 |  |
| `opentelemetry-exporter-otlp-proto-http` | 1.45.2 | Apache-2.0 |  |
| `opentelemetry-proto` | 1.45.2 | Apache-2.0 |  |
| `opentelemetry-sdk` | 1.45.2 | Apache-2.0 |  |
| `opentelemetry-semantic-conventions` | 0.66b2 | Apache-2.0 |  |
| `overrides` | 7.7.0 | Apache-2.0 |  |
| `packaging` | 26.3 | Apache-2.0 OR BSD-2-Clause |  |
| `pandas` | 3.1.1 | BSD-3-Clause |  |
| `pillow` | 13.0.0 | MIT-CMU | wheel bundles libjpeg-turbo, libpng, libtiff, libwebp, libavif, freetype, harfbuzz, lcms2, openjpeg, xz, zstd, brotli, libxcb (all permissive) |
| `platformdirs` | 4.14.5 | MIT |  |
| `pooch` | 1.9.0 | BSD-3-Clause |  |
| `portalocker` | 4.4.2 | BSD-3-Clause |  |
| `propcache` | 0.5.4 | Apache-2.0 |  |
| `protobuf` | 7.36.2 | BSD-3-Clause |  |
| `pyarrow` | 26.0.1 | Apache-2.0 |  |
| `pydantic` | 2.14.3 | MIT |  |
| `pydantic_core` | 2.50.4 | MIT |  |
| `pygments` | 2.21.0 | BSD-2-Clause |  |
| `python-dateutil` | 4.0.0 | BSD-3-Clause |  |
| `pytorch-lightning` | 2.6.6 | Apache-2.0 |  |
| `pyyaml` | 6.0.3 | MIT |  |
| `regex` | 2026.11.7 | Apache-2.0 AND CNRI-Python |  |
| `requests` | 2.34.2 | Apache-2.0 |  |
| `rich` | 15.0.0 | MIT |  |
| `sacrebleu` | 2.6.0 | Apache-2.0 |  |
| `safetensors` | 0.8.0 | Apache-2.0 |  |
| `scikit-learn` | 1.9.1 | BSD-3-Clause | wheel bundles libgomp (GPL-3.0-or-later WITH GCC-exception-3.1) |
| `scipy` | 1.18.1 | BSD-3-Clause | wheel bundles OpenBLAS, libgfortran and libquadmath as numpy |
| `sentencepiece` | 0.2.3 | Apache-2.0 | wheel bundles libgomp as scikit-learn |
| `setuptools` | 84.2.1 | MIT |  |
| `shellingham` | 1.5.4 | ISC |  |
| `smart_open` | 9.0.2 | MIT |  |
| `sniffio` | 1.3.1 | MIT OR Apache-2.0 |  |
| `sortedcontainers` | 2.4.0 | Apache-2.0 |  |
| `strenum` | 0.4.15 | MIT |  |
| `sympy` | 1.14.0 | BSD-3-Clause |  |
| `tabulate` | 0.10.0 | MIT |  |
| `tenacity` | 9.2.1 | Apache-2.0 |  |
| `tensorboard` | 2.21.0 | Apache-2.0 |  |
| `tensorboard-data-server` | 0.7.2 | Apache-2.0 |  |
| `text-unidecode` | 1.3 | Artistic-1.0 OR GPL-2.0-or-later | dual-licensed; **taken under Artistic-1.0** (not the GPL option) |
| `text2num` | 3.1.0 | MIT |  |
| `threadpoolctl` | 3.8.0 | BSD-3-Clause |  |
| `tokenizers` | 0.23.3 | Apache-2.0 |  |
| `toml` | 0.10.2 | MIT |  |
| `toolz` | 1.2.0 | BSD-3-Clause |  |
| `torch` | 2.13.0+cpu | BSD-3-Clause | bundled components: Apache-2.0, Apache-2.0 WITH LLVM-exception, BSD-2-Clause, BSL-1.0, MIT (wheel `License-Expression`); CPU-only wheel (`+cpu`, download.pytorch.org/whl/cpu); bundles libgomp as scikit-learn; no `nvidia-*` or `triton` package |
| `torchmetrics` | 1.9.0 | Apache-2.0 |  |
| `tqdm` | 4.70.1 | MPL-2.0 AND MIT | MPL-2.0 for most files, MIT for the rest; as certifi |
| `transformers` | 5.22.2 | Apache-2.0 |  |
| `truststore` | 0.10.5 | MIT |  |
| `typer` | 0.28.0 | MIT |  |
| `typing-inspection` | 0.4.5 | MIT |  |
| `typing_extensions` | 4.16.0 | PSF-2.0 |  |
| `tzdata` | 2026.6 | Apache-2.0 |  |
| `urllib3` | 2.8.0 | MIT |  |
| `wandb` | 0.31.0 | MIT |  |
| `webdataset` | 1.0.2 | BSD-3-Clause |  |
| `werkzeug` | 3.1.9 | BSD-3-Clause |  |
| `whisper_normalizer` | 1.0.0 | MIT |  |
| `wrapt` | 2.5.2 | BSD-2-Clause |  |
| `xxhash` | 4.0.2 | BSD-2-Clause |  |
| `yarl` | 1.25.1 | Apache-2.0 |  |
