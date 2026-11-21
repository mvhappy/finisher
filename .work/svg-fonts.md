# svg-fonts

## Goal
SVG pinned fonts in looks: #130 (text bound with the faces before shaping) and #275 (looks and
`media.svgCheck` convert with the same pinned faces; `FONT_UNPINNED` as a drawn part skip).

## Status
- #130 built (954dc35c8): `fin_graphics::svg::{Faces, sanitise_for}`.
- #275 worker half built (68689a6d0): check params/result `faces`, `SvgChecked.faces`, look
  faces, `PictureProvider::notes`. Unverified: backed up from a worktree, no recorded run.
- #275 host half not built: finisherd submits checks with the faces of the families an SVG asks
  for, keys and lists verdicts by them (`media/svg-check.ts`, `svg-verdict.ts`, `media.look.ts`).

## Next step
- Merge integration; verify the worker half; build the host half test-first; review; land.

## Blockers/questions
- None (the media branches it waited for have landed).

## Last verification
- None yet.
