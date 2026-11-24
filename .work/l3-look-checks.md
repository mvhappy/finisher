# l3-look-checks

Goal: #568 SVG look checks one at a time per server (shared looks queue); #569 backstop for a look's job never dispatched.
Status: both implemented (ea7e82154, 040fde6fd); vitest 181 pass, typecheck pass.
Next step: review (claude reviewer), fix findings, re-merge integration, targeted checks, land.
Blockers/questions: none. gates clippy -p fin-workers fails on integration too (#656).
Last verification: 2026-11-24 vitest media-svg-check, media-svg-faces, template-check(+deadline), svg-verdict, look-check-backstop, asset-probe, asset-place: 181 pass; finisherd tsc pass.
