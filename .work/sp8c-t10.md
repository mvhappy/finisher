# sp8c-t10

## Goal
Plan 8C Task 10: VAD chunking, TDT and whisper decoding, transcript assembly (`fin-speech`).

## Status
- Task 10 implemented (d3ddc15c); review fixes landed: long-region chunking (no chunk under
  half a chunk but the last), whisper refuses non-finite logits, VAD params bounded at
  600,000 ms, SentencePiece control pieces drop, one shared `fin_core::analysis::forbidden_char`.
- Documented, not implemented: whisper's non-speech symbol suppression, NFC in filler folding
  (no Unicode-tables dependency allowed), TDT `max_symbols` counting (Task 11 checks vs NeMo).
- A0 hashes unchanged (no `SPEECH_VERSION` bump); native and wasm32-wasip1 agree.

## Next step
Coordinator review and merge into sp8c-v2.

## Blockers/questions
None.

## Last verification
2026-11-18: `cargo test -p fin-speech`, `cargo test -p fin-core`, clippy `-D warnings`, fmt,
wasm32-wasip1 A0 run, check-a0-history, check-file-size, check-commit-messages: all pass.
