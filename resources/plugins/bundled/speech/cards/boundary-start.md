# Word boundaries (`finisher/boundary-start`): interim, no model

- **What:** `@finisher/speech` places each word's start and end from the aligner's CTC span
  (wav2vec2-base-960h, Viterbi word spans in `fin-speech`).
- **Now (8C Task 21):** **no boundary model ships.** Starts and ends are the raw CTC span's
  (`models.corrector: "none"` in every transcript; the `endRules` param offers only `raw` and
  its fixed offsets). The spike's own corrector (fitted to MFA conventions, architecture
  §27.4) is not used.
- **Languages:** **none is offered yet.** The analyzer's `appliesTo.languages` is empty, so every
  request is refused `ANALYSIS_LANGUAGE_UNSUPPORTED` and its library stage is not registered: a
  language is offered only by the commit that records its pass of the quality gate (≥ 95 % of
  word starts and of word ends within [−125, +45] ms of human labels; plan 8C Decision 24).
- **Later:** Task 24 trains the start corrector (`data/boundary-start-v1.bin`, MIT, ours) on
  permissive data only (LibriSpeech, MLS, Common Voice, filtered MUSAN music; MFA references),
  and Task 25 selects each language's end rule on the owner's permissive labels; that commit
  replaces this card with the model's data card and bumps the analyzer's version.
