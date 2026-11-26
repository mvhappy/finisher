# Whisper large-v3-turbo (`whisper-large-v3-turbo`)

- **What:** multilingual speech recognition with the language forced; `@finisher/speech` uses it
  for uk, de, es, fr and pt-BR.
- **Upstream:** huggingface.co/openai/whisper-large-v3-turbo at commit
  `41f01f3fe87f28c78e2fbf8b568835947dd65ed9` (2024-10-04 16:51 CEST): `model.safetensors`
  (1,617,824,864 bytes, SHA-256
  `542566a422ae4f3fd23f1ba11add198fca01bbf82e66e6a2857b3f608b1eb9d1`) and the configuration and
  vocabulary files listed with their SHA-256s in `models.lock.json`.
- **Licence:** MIT, read at that commit (the card's YAML `license: mit`; it was `apache-2.0` at
  the nine commits before, also permissive). openai/whisper's `LICENSE`: MIT, "Copyright (c)
  2022 OpenAI"; "Whisper's code and model weights are released under the MIT License".
- **Attribution:** Whisper large-v3-turbo by OpenAI, Copyright (c) 2022 OpenAI, MIT.
- **Changes:** converted to ONNX by `scripts/models/convert/` (fp32); the vocabulary files are
  used as published. Published at
  huggingface.co/finisher-editor/finisher-whisper-large-v3-turbo-onnx, commit
  `fbf469778a099c7f0345a61b2b61fab48b830923` (2026-11-26 16:04 CET), with its own model card
  and `conversion.json`; `models.lock.json` pins that commit and each file's SHA-256.
- **Training data (pl §18.2):** the card says "No information provided" for this checkpoint;
  OpenAI's Whisper papers describe weakly supervised web audio (large-v3: 1 million hours of
  weakly labelled and 4 million hours of pseudo-labelled audio), and turbo is large-v3 with its
  decoder pruned to 4 layers and fine-tuned. No Finisher data trained it.
