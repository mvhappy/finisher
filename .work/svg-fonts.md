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
- Fix the re-review's must-fix items (below), then targeted checks, land.

## Re-review (codex, of 8b503a5f8..8823324b4) must-fix
- R1 marker pre-pass parses every path once any marker exists; arcs expand unbounded (graph.rs:473, marks.rs:46).
- R2 worker pinned_faces intersects sidecar with project pins: may shape with a subset (svgs.rs:206,351).
- R3 warm raster cache hit skips look_faces: draws a face since removed (svgs.rs:379, preview_frames.rs:207).
- R4 server skips file ID on Windows, worker compares it (svg-faces.ts:103, open/windows.rs:186).
- R5 writeLookSvgChecks skips later assets of one fingerprint: healthy twin starved (svg-check.ts:447,579).
- R6 two drift paths return before back-off (svg-check.ts:486,400).
- Optional: `Z` charged twice as a mid marker placement (marks.rs:46, walk.rs:131).
- Re-review of the review fixes; the full test set; land; close #130 and #275.
- File issues for the spec's new residuals (marker non-text content per placement, huge arcs).

## Blockers/questions
- None open.

## Last verification
- cargo test fin-graphics (103), fin-workers media_svgs+media_svg_check (22), fin-media (235);
  clippy fin-media/fin-workers/fin-graphics --all-targets and fin-wasm (wasm32) -D warnings;
  fmt --check; check-crate-deps, check-crate-age: pass.
- vitest media-svg-faces, media-svg-check, svg-verdict, media-look-kind, preview-frames: 108
  pass; finisherd typecheck, check-generated-types, check-file-size: pass.
