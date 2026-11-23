# svg-fonts

## Goal
SVG pinned fonts in looks: #130 (text bound with the faces before shaping) and #275 (looks and
`media.svgCheck` convert with the same pinned faces; `FONT_UNPINNED` as a drawn part skip).

## Status
- Integration merged (6b04f7eb1); clippy-allow.json conflict kept both entries.
- #130 (954dc35c8) and #275's worker half (68689a6d0) built and verified after the merge of
  sp4c-edit-breadth (4ee6de2d5); #275 host half built (`media/svg-faces.ts`, `svg-check.ts`).
- Owner decisions built (4b308a89a): `facesRefused` and `faceMissing` not retryable; a file
  changed under one fingerprint is `changed`, never staged or checked.
- Codex review of 8b503a5f8 fixed: marker text per placement and `font-variation-settings` of
  at most 16 entries (pre-pass version 6); a look shapes with exactly its check's faces or none;
  host font files checked as the look checks them; drift back-off per file and pass bytes.

## Next step
- Re-review R1-R6 fixed (da5998b04..14d1ba17e), targeted checks green; Codex review of those
  commits (codex_o out until 01:34 CET 2026-11-24), Opus review (claude-o) of the fixes: one must-fix (R3 per-frame font re-hash), being fixed; then land.

## Open (become issues at landing)
- Opus review opt 3: a drifted font's back-off is keyed on the SVG file, not the font (svg-check.ts:407,451).
- Opus review opt 5: an unpinned check face is faceMissing (final), otherFaces would fit (svgs.rs:139).
- Opus review opt 6: marks.rs:170 relies on kurbo's doc-hidden ArcAppendIter.
- svg-check.ts is 599 lines (cap 600): split before the next change.

## Blockers/questions
- None open.

## Last verification
- 2026-11-23 after 14d1ba17e: `pnpm e2e render` PASS on lavapipe (FIN_GPU=software,
  FIN_REQUIRE_GPU=1, VK_ICD_FILENAMES at the user-local lavapipe ICD); root vitest of the 5 SVG
  files 113/113; fin-graphics 105, fin-media 235, fin-workers SVG 29; gates 51/52 (#549).
- cargo test fin-graphics (103), fin-workers media_svgs+media_svg_check (22), fin-media (235);
  clippy fin-media/fin-workers/fin-graphics --all-targets and fin-wasm (wasm32) -D warnings;
  fmt --check; check-crate-deps, check-crate-age: pass.
- vitest media-svg-faces, media-svg-check, svg-verdict, media-look-kind, preview-frames: 108
  pass; finisherd typecheck, check-generated-types, check-file-size: pass.
