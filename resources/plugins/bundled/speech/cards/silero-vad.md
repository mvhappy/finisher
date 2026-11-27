# Silero VAD (`silero-vad`)

- **What:** voice activity detection; `@finisher/speech` cuts audio into speech regions with it.
- **File:** `silero_vad.onnx`, upstream's own ONNX export (opset 16, fp32), 2,327,524 bytes,
  SHA-256 `1a153a22f4509e292a94e67d6f9b85e8deb25b4988682b7e174c65279d8788e3`.
- **Upstream:** github.com/snakers4/silero-vad, tag `v6.2.3` = commit
  `5cd7945676eb32225748052e2e6a0580e4686a08` (2026-09-23 13:31 CEST),
  `src/silero_vad/data/silero_vad.onnx`.
- **Licence:** MIT, read at that commit (`LICENSE`, unchanged since 2020-11-23):
  "Copyright (c) 2020-present Silero Team". The copyright and permission notice travel with the
  file (`THIRD_PARTY_NOTICES.md`).
- **Attribution:** Silero VAD by the Silero Team, MIT.
- **Changes:** none; the file is used as published.
- **Training data (pl §18.2):** upstream states the model was trained on a large corpus of
  speech and noise covering many languages; it publishes no dataset list. No Finisher data
  trained it.
