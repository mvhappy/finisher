# fu-6f-t17-lottie

## Goal
6F Task 17: Lottie layers through dotlottie-web 0.82.1 in the Lottie worker; frame rule, slot
JSON and text-slot images shared with native (one definition); off until Task 18 (`enabled`).

## Status
- Implemented and pushed: graphic_time, lottie-plan split, fin-container::dotlottie, fin-wasm
  lottie_frame + bindings, Lottie worker/slots/host, media.templateVerdict, harness row.
- Judge rulings recorded in the plan's Task 17 "As built".

## Next step
- Main wasm is 13,713,624 B, over the 12 MiB budget: apply the judge's ruling on it.
- Finish the verification sweep (clippy, crate tests, gates) and record it here.

## Blockers/questions
- Wasm size budget: ruling pending (raise with a plan note vs third build vs tooling).

## Last verification
- cargo test -p fin-wasm --test lottie_frame: 6 pass. vitest lottie-slots + lottie-host: 7 pass.
- vitest template-verdict, contracts scopes/output-conventions: pass.
- harness lottie: 3 pass (chromium, electron, electron-open-codecs).
