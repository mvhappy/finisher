# l3-584-svg-drift

Goal: #584 must-fix items: font drift back-off key (host), marker-mid TREE walk into `<defs>` (pre-pass); optional twin-grouping and twin-test nits.

Status:
- Item 1 (font drift, svg-check.ts): done, with both optional nits.
- Item 2 (unused definitions under a marker-mid group): done; SVG_PREPASS_VERSION 8.

Next step: hand back for review/merge into sp4c-edit-breadth.

Blockers/questions: none.

Last verification: cargo test fin-graphics 106, fin-media 238, fin-workers media_svgs+media_svg_check 23; clippy -D warnings fin-graphics/fin-media clean; vitest media-svg-faces/media-svg-check/svg-verdict 75/75; finisherd tsc clean; gates 53/53.
