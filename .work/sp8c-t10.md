# sp8c-t10

## Goal
Plan 8C Task 10: VAD chunking, TDT and whisper decoding, transcript assembly (`fin-speech`).

## Status
- Task 10 implemented (d3ddc15c); review fixes landed: long-region chunking (every piece of a cut region, the last too, at least
  half a chunk), whisper refuses non-finite logits, VAD params bounded at
  600,000 ms, SentencePiece control pieces drop, one shared `fin_core::analysis::forbidden_char`.
- Documented, not implemented: whisper's non-speech symbol suppression, NFC in filler folding
  (no Unicode-tables dependency allowed), TDT `max_symbols` counting (Task 11 checks vs NeMo).
- A0 hashes unchanged (no `SPEECH_VERSION` bump); native and wasm32-wasip1 agree.

## Next step
Merge into sp8c-v2 (re-check approved the fixes; tail rule added after it).

## Blockers/questions
None.

## Last verification
2026-11-18: tail rule: `cargo test -p fin-speech` (A0 unchanged), clippy `-D warnings`, fmt, check-file-size: pass.
