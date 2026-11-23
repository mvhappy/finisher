# md1-419-wasm-node-checks
Goal: #419, build-wasm.test.mjs runs fin-wasm's Node checks (t0.mjs, a0.mjs) when the wasm build exists.
Status: implemented; skips without a build (checked); not yet run against a real build (host overloaded).
Next step: build wasm (node scripts/build-wasm.mjs), run FIN_REQUIRE_WASM=1 node --test scripts/build-wasm.test.mjs, Codex review, land.
Blockers/questions: none.
Last verification: node --test scripts/build-wasm.test.mjs without a build (t0/a0 skip).
