# sp7h-t12-speech (7H Task 12, #830)

## Goal
The five speech tasks (plan 7H Task 12): corpus fixtures pinned by hash, mechanical references,
word tables, oracle and null solution proven by `pnpm eval check`.

## Status
- Done: libri-keep-passage, mls-es-two-takes, ami-fillers, ami-one-speaker; fixtures pinned
  (LibriSpeech, MLS, AMI); `member` fixtures, FLAC decoder, `utterances` recipe, amiWords
  segments; 8C met in the runner; words/reference take the key's tag.
- Review of 143ccfde2 fixed: ami-fillers bounds from word counts, libri edge gap documented,
  AMI roles from pinned meetings.xml, unpack caps, per-member within.
- Open: caption-too-long (owner question below). Not merged; the coordinator lands it.

## Next step
Owner answers the questions below; then build caption-too-long (or drop it from the plan).

## Blockers/questions
- caption-too-long: the eval server has no fonts (offline), so no caption is measured, no
  CAPTION_OVERFLOW happens and noOverflow fails closed. Needs a runner change: seed the eval
  server's font cache with pinned catalog fonts. Also Elephants Dream ships only H.264/DivX
  (not decoded on Linux) and has no mechanical timed captions.
- ami-one-speaker: 8C v1 has no diarization, so a real agent cannot tell speakers apart; keep
  needs ["8C"] (as planned) or add a need that skips it until diarization exists?

## Last verification
2026-11-28 (after the re-check fixes): speech-tasks test cached and with FIN_REQUIRE_MEDIA=1; `pnpm eval check` 9/9 ok; cold rebuild 226 MB, hashes match; `node scripts/gates.mjs` 59/59; script tests 76/76; eval tests touched 42/42; eval package tests touched pass (record.test needs a test-hooks default fin-node).
