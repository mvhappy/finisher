# fu-788-shared-audio-table

## Goal
#788: a mix's decoders of one asset share one audio sample table; the #224 preflight counts it once.

## Status
- Implemented: fin-container `ParsedFile`, fin-codecs `AudioShare`, fin-workers verdict share, finisherd estimate.
- Review fixes: non-MP4 sources count a table per decoder (`SourceTables.shared` from the file name); spec updated.

## Next step
- Owner review, then land into sp4c-edit-breadth and close #788 citing the merge.

## Blockers/questions
- AUDIO_DECODER_BYTES (2 MiB) measured on Linux only (symphonia AAC, libopus); macOS/Windows OS decoders unmeasured.

## Last verification
- cargo test -p fin-workers -p fin-container -p fin-codecs: 1051 passed; clippy -D warnings clean.
- vitest media-table-memory, media-pools, media-probe-worker: 57 passed (with the test-hooks fin-node build); node scripts/gates.mjs: pass.
