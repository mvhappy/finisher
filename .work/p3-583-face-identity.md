# p3-583-face-identity

## Goal
#583: finisherd judges a font asset file with the look worker's own opener.

## Status
- Done; review (Opus 5.5, claude-m): no blockers, optional 1-4 and 7 applied; 5, 8 -> #636.

## Next step
- Land; close #583.

## Blockers/questions
- Owed (#636): a real ReFS run (the test PC has NTFS only).

## Last verification
- Linux: fin-library open_absolute/open_unix, fin-workers media_thumbs/probe_deep/look pass;
  clippy (fin-library, fin-node, fin-workers) clean; fin-node vitest 263 passed; svg-faces
  pass; gates 54/54. Full workspace set not run: disk (25 GB free, a full build fills it).
- Windows 11: fin-library open_absolute + open_windows pass (128-bit high half); vitest
  original-matches + svg-faces 24 passed; clippy fin-library/fin-workers clean.
