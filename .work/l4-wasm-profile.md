# l4-wasm-profile

Goal: wasm-only cargo profile (codegen-units 1, strip symbols) for the browser wasm build.

Status: done and verified; pushed to home/l4-wasm-profile, not merged (integration owner merges).

Next step: none.

Blockers/questions:
- build-skew-next.mjs still builds its "next" skew wasm with --release (own harness build, not shipped); change only if the owner wants it small too.

Last verification: build-wasm main 14,200,342 -> 10,153,466 B, worklet 598,897 -> 469,987 B; build-wasm test, t0, preview tests, gates run on this branch.
