# fu-788-shared-audio-table

## Goal
#788: a mix's decoders of one asset share one audio sample table; the #224 preflight counts it once.

## Status
- Implemented: fin-container `ParsedFile`, fin-codecs `AudioShare`, fin-workers verdict share, finisherd estimate.

## Next step
- Owner review, then land into sp4c-edit-breadth and close #788 citing the merge.

## Blockers/questions
- AUDIO_DECODER_BYTES (2 MiB) measured on Linux only (symphonia AAC, libopus); macOS/Windows OS decoders unmeasured.

## Last verification
- cargo test -p fin-workers -p fin-container -p fin-codecs: 1049 passed; clippy -D warnings clean.
- vitest media-table-memory, media-pools, media-probe-worker: pass; node scripts/gates.mjs: pass.
