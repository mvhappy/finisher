# sp6d-g: 6D Batch G (Tasks 25-27), issues #125 #126 #127

## Goal
Plan `docs/superpowers/plans/2026-11-14-sub-project-6d-layers.md` Batch G: the e2e `layers` scenario (25),
Linux validation (26), spec as built, notices and tracker (27). Then merge integration and run the full set.

## Status
- [x] 25 e2e `layers`, goldens, CI: `8b245127` (handoff), `5375cffe` (red), `2b0e9c8b` (goldens), `86d2b143`,
  `88f71b88`. Review: one review, no blockers; three Shoulds fixed: S1 replay grants checks only when
  trusted `584665ad`; S2 stored-deflate PNG, re-blessed t0 `ff3b277e`; S3 filed #270. Optional: gate
  `dd0b0927`, copyJobAside `2ae82ec4`; corpus skips filed #274.
- [x] 26 Linux validation: `f00297f8` (harnesses), `939785dc`, `9fb05629` (spec §28); not separately
  reviewed. macOS rows on #235, Windows rows on #234.
- [x] 27 spec as built (media spec revision 6, §28 and the As built (6D) notes; arch §27 item 32; pl §3.9,
  §10.3, §10.4), notices checked (no change), plan ticked: commit `docs: 6D as built`. Not reviewed yet.

## Residuals (Gitea, label 6D)
- #128 #129 #130 #131 #238 #239 #253 (earlier batches); #268 caption budget; #269 hardware Vulkan rows;
  #270 adjustment-layer command; #271 main.rs usage; #272 T0 other classes; #273 CI T0 digest;
  #274 corpus expected skips; #275 SVG text pins; #276 6F thorvg parity; #8 per-kind reader fence.

## Next step
- Coordinator lands `sp6d-g` (the landing commit deletes this file).

## Blockers/questions
- none

## Last verification
- Before the integration merge: fin-workers 469/0, clippy, gates 41, pnpm e2e 21 scenarios.
