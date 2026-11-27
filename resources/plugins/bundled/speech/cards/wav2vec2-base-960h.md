# wav2vec2-base-960h (`wav2vec2-base-960h`)

- **What:** CTC character posteriors at 20 ms; `@finisher/speech` aligns every language's
  normalised words with them (Viterbi word spans).
- **Upstream:** huggingface.co/facebook/wav2vec2-base-960h at commit
  `22aad52d435eb6dbaf354bdad9b0da84ce7d6156` (2022-11-14 22:37 CET): `model.safetensors`
  (377,607,901 bytes, SHA-256
  `8aa76ab2243c81747a1f832954586bc566090c83a0ac167df6f31f0fa917d74a`), `vocab.json` and the
  configuration files listed in `models.lock.json`.
- **Licence:** Apache-2.0, read at that commit (the card's YAML `license: apache-2.0`; the
  repository has no `LICENSE` or `NOTICE` file, so the card's tag is the grant). Apache-2.0's
  terms apply: the licence text and any NOTICE travel with the files, changes are stated, and
  §3's patent termination is accepted (`THIRD_PARTY_NOTICES.md`).
- **Attribution:** wav2vec2-base-960h by Facebook AI Research, Apache-2.0.
- **Changes:** converted from safetensors to ONNX by `scripts/models/convert/` (fp32); weights
  unchanged. Published at
  huggingface.co/finisher-editor/finisher-wav2vec2-base-960h-onnx, commit
  `3d182528bf69072ab60afd07b651dd00c8d1ef82` (2026-11-26 16:04 CET), with its own model card
  and `conversion.json`; `models.lock.json` pins that commit and each file's SHA-256.
- **Training data (pl §18.2):** pretrained and fine-tuned on 960 hours of LibriSpeech (CC BY
  4.0); no Finisher data trained it.
