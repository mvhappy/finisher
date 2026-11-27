# fu-6f-t8-async-device

## Goal
6F Task 8 (#148, task issue #802): one encode path, native (block_on) and wasm (async) drivers; `Gpu::open_web`, `Clock`, `read_async`, fin-wasm `Compositor` binding (`open`, `renderReadback`).

## Status
- Re-check of d34e5b247: no blockers; nit fixed. Integration b640a47f0 (6F Task 17) merged.
- Ready to land except the wasm size budget: main 15,069,585 B vs 14,680,064 (base b640a47f0: 14,226,826 B); worklet 598,723 B both.

## Next step
- Coordinator lands after review once the budget fix is in; rebuild dist/wasm then.

## Blockers/questions
- Wasm size budget (L4): this branch adds 842,759 B to the main build.
- WASI tests (CI ci.yml line 192) built here but not run: no wasmtime on this host.

## Last verification (integration b640a47f0 merged)
- fin-wasm 18 suites / 175 pass; build-wasm node test 14/14 (FIN_REQUIRE_WASM=1).
- fin-compositor web_api 3/3 (byte comparison vs the before digests matched), reference 24/24.
- cargo check fin-compositor wasm32-wasip1 --features reference: ok.
- clippy -D warnings fin-wasm wasm32 and --all-targets: clean.
- node scripts/gates.mjs: all 58 passed. build-wasm.mjs: fails on the size budget only.
