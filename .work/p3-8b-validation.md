# p3-8b-validation

## Goal
8B Task 19 (cross-platform validation, per row and OS cell) and Task 20's measured results in
spec 8 §24.4 (#194), plus the 756 KiB doc comments; 8A Task 15's macOS/Windows rows ride along.

## Status
- Decisions A–D recorded; plugins-budgets.test.ts (opt-in); 756 KiB comments fixed
  (core-types regenerated); broker localhost-on-the-system-resolver case.
- Linux (Node 24.22, load ~6): cold p50 native 19.6 ms, Node 55.6 ms; warm p95 10.8-13.6 ms;
  row on adds ~2-4 ms. Pack hash (captions-basic as @xwin/): sha256 077d5be2…2e51, tree 94c7da73…0497.

## Next step
- Codex review; gates; land; close #194. Then 8A §23.5 on its own branch (patch kept aside).

## Blockers/questions
- 8A: the NAS-share and synced-folder registry rows need the share's access (owner).

## Last verification
- macOS 27 and Windows 11 (8aa9e0b8): budgets in §15.4 everywhere; pack hash identical on all
  three; fin-registry and e2e plugins(/plugin-code) pass; full suites red elsewhere (#448, #449).
- Linux: plugins-egress 19/19; fin-plugin-api tests ok; file-size gate ok.
