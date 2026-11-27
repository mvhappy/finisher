# Parakeet-TDT 0.6B v2 (`parakeet-tdt-0.6b-v2`)

- **What:** English speech recognition (FastConformer encoder, TDT decoder), the `en` model of
  `@finisher/speech`.
- **Upstream:** huggingface.co/nvidia/parakeet-tdt-0.6b-v2 at commit
  `ae9ad07059c7c739ffaf932226a8fe64ae2620b0` (2026-06-29 21:00 CEST), file
  `parakeet-tdt-0.6b-v2.nemo`, 2,472,222,720 bytes, SHA-256
  `d99e39955c9d3d0350d8fb7c75e40c64a2b2eaeb003883d7c941fd2e8747b28c` (the same file since
  `9101a745`, 2025-05-01).
- **Licence:** CC-BY-4.0 (https://creativecommons.org/licenses/by/4.0/), read at that commit:
  the card's YAML `license: cc-by-4.0`, "GOVERNING TERMS: Use of this model is governed by the
  CC-BY-4.0 license", "Use Case Restrictions: Abide by CC-BY-4.0 License". The card's "Ethical
  Considerations" paragraph is advisory ("should"); no separate binding terms. CC-BY-4.0 at all
  17 commits of NVIDIA's repository (plan 8C, "Licence check (2026-11-16)").
- **Attribution (CC BY 4.0 §3(a)):** "Parakeet-TDT 0.6B v2 by NVIDIA
  (huggingface.co/nvidia/parakeet-tdt-0.6b-v2), licensed under CC BY 4.0. Changes: converted
  from the NeMo checkpoint to ONNX (fp32) by the Finisher project; weights unchanged."
- **Changes:** converted to ONNX by `scripts/models/convert/` (fp32, no quantisation). Published
  at huggingface.co/finisher-editor/finisher-parakeet-tdt-0.6b-v2-onnx, commit
  `13bbdb2266ce91b0dc34cdab6ff4fe493af8fb1f` (2026-11-26 16:04 CET), with its own model card
  and `conversion.json`; `models.lock.json` pins that commit and each file's SHA-256.
- **Training data (pl §18.2):** NVIDIA's Granary dataset, about 120,000 hours of English speech
  (the card's "Training Dataset" section); no Finisher data trained it.
