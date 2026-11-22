# svg-fonts

## Goal
SVG pinned fonts in looks: #130 (text bound with the faces before shaping) and #275 (looks and
`media.svgCheck` convert with the same pinned faces; `FONT_UNPINNED` as a drawn part skip).

## Status
- #130 (954dc35c8) and #275's worker half (68689a6d0) built and verified after the merge of
  sp4c-edit-breadth (4ee6de2d5); #275 host half built (`media/svg-faces.ts`, `svg-check.ts`).
- Owner decisions built: a kept faced refusal is listed (`SvgChecked.facesRefused`), its part
  skip `facesRefused`, not retryable; a pinned face with no bytes is `faceMissing`, not
  retryable; a file changed under one fingerprint is `changed` and backed off by the faced
  `ensure`, never staged or checked.

## Next step
- Codex review of the branch; the full test set; land; close #130 and #275.

## Blockers/questions
- None open.

## Last verification
- cargo test fin-workers media_svgs+media_svg_check (21), fin-graphics (100), fin-media (235): pass.
- clippy fin-media fin-workers --all-targets, fin-wasm (wasm32) -D warnings; fmt --check: pass.
- vitest media-svg-faces, media-svg-check, svg-verdict, media-look-kind, preview-frames: 106
  pass; finisherd typecheck, check-generated-types, check-file-size: pass.
