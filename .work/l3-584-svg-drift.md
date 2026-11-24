# l3-584-svg-drift

Goal: #584 must-fix items: font drift back-off key (host), marker-mid TREE walk into `<defs>` (pre-pass); optional twin-grouping and twin-test nits.

Status:
- Item 1 (font drift, svg-check.ts): done, with both optional nits.
- Item 2 (walk.rs `under_mid` into `<defs>`): open.

Next step: failing SVG case for item 2 in fin-graphics pre-pass tests, then the walk fix; bump SVG_PREPASS_VERSION if verdicts change.

Blockers/questions: none.

Last verification: vitest media-svg-faces, media-svg-check, svg-verdict 75/75; finisherd tsc clean.
