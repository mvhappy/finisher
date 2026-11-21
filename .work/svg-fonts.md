# svg-fonts

## Goal
SVG pinned fonts in looks: #130 (text bound with the faces before shaping) and #275 (looks and
`media.svgCheck` convert with the same pinned faces; `FONT_UNPINNED` as a drawn part skip).

## Status
- #130 (954dc35c8) and #275's worker half (68689a6d0) built and verified after the merge of
  sp4c-edit-breadth (4ee6de2d5).
- #275 host half built: `media/svg-faces.ts`, faced checks and `lookPass` in `svg-check.ts`,
  `media.svgCheck` grants and copies `in/fonts/<sha256>`, `media.svgVerdict` answers faceless.

## Next step
- Review the host half; owner answers to the questions below; land; close #130 and #275.

## Blockers/questions
- A faced refusal lists the faceless pass: the worker's part skip still says
  `otherFaces, retryable: true` (say refused, not retryable?).
- The preview client (fin-wasm `rasterSvg`) converts with no faces: once it gets faces, the
  `media.svgVerdict` request or answer must name them (a contract change).
- A changed file under one fingerprint: the faced check keeps a verdict for the new bytes, and
  each later look stages the file again until the fingerprint moves.

## Last verification
- cargo test fin-workers media_svgs/media_svg_check, fin-graphics, fin-testfonts: pass.
- vitest media-svg-faces, media-svg-check, svg-verdict, media-look-kind, preview-frames,
  asset-probe: 113 pass; finisherd typecheck, check-generated-types, check-file-size: pass.
