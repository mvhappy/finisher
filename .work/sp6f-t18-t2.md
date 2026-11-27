# sp6f-t18-t2 — 6F Task 18 (#808): T2 measurement and the pair lock

## Goal
Measure T2 (native thorvg v1.1.3 vs dotlottie-web 0.82.1, every frame >= 60 dB) on the generated
corpus; on a pass write `third_party/lottie-pair.json` and enable client Lottie; on a fail keep it off.

## Status
- Built: corpus `fin-graphics::lottie::t2` (24 templates, 504 frames), `examples/t2_native.rs`,
  `quality::{psnr_rgba8, premultiply_rgba8}`, harness `t2-rows.ts` + `specs/t2.spec.ts`.
- Measured: FAIL. min 55.77 dB, 27/504 frames under 60 dB (linear_gradient 18, image_layer 9), all max |d| 1;
  342 byte-identical. Cause: thorvg's truncating UNPREMULTIPLY behind dotlottie-web's straight buffer
  (all 504 frames match native after that same UNPREMULTIPLY). Plan Task 18 as-built note has the table.
- No dotlottie-web >= 7 days old embeds thorvg 589bc412 (0.82.0-0.83.2: ce12cdd0; 0.81.0: 019d18c7).
- Client Lottie stays off; no lock file; `t2_parity` fails by design until decided.

## Next step
- Owner question 1 (taken by the controller): pick a path, then re-run `pnpm --filter @finisher/preview harness t2`.

## Blockers/questions
- Owner question 1: T2 fails on the straight-buffer round trip, not on rendering.

## Last verification
- 2026-11-27: t2_corpus and quality tests pass; harness t2: pair_lock_matches_pins pass, t2_parity fail (above).
