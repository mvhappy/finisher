# sp6f-t18-t2 — 6F Task 18 (#808): T2 measurement and the pair lock

## Goal
Measure T2 (native thorvg v1.1.3 vs dotlottie-web 0.82.1, every frame >= 60 dB) on the generated
corpus; on a pass write `third_party/lottie-pair.json` and enable client Lottie.

## Status
- Owner question 1 answered 2026-11-27: compare straight RGBA (native un-premultiplied by thorvg's rule).
- PASS: 504/504 frames byte-identical (pixel-identical); lock written; client Lottie enabled.
- Decision recorded: plan Decision 20 (2), Owner question 1, Task 18 as built; spec §11.1 and §13.2 T2.

## Next step
- Merge home/sp4c-edit-breadth, re-verify, push; the controller lands it.

## Blockers/questions
- None.

## Last verification
- 2026-11-27: fin-media quality tests, preview package tests, harness t2 (pair_lock_matches_pins, t2_parity) pass.
