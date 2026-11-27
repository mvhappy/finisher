# fu-6f-t8-async-device

## Goal
6F Task 8 (#148, task issue #802): one encode path, native (block_on) and wasm (async) drivers; `Gpu::open_web`, `Clock`, `read_async`, fin-wasm `Compositor` binding (`open`, `renderReadback`).

## Status
- Review at 095714447 addressed: B1 (WASI cfg) and optional items 1-4 fixed; 5 left with a reason (As-built note).
- Ready to land except the wasm size budget (main 13,445,078 B vs 12,582,912; L4 owns the fix).

## Next step
- Coordinator lands after review once the budget fix is in; rebuild dist/wasm then.

## Blockers/questions
- Wasm size budget (L4).
- WASI tests (CI ci.yml line 192) built here but not run: no wasmtime on this host.

## Last verification (integration 850dcd5e4 merged)
- fin-compositor: --lib 75, web_api 3/3 (byte comparison vs the before digests matched), reference 24/24, gpu 21 (+1 ignored).
- fin-wasm 17 suites / 167 pass; fin catalogue_details 7/7; fin-errors 21 pass.
- clippy -D warnings clean: fin-compositor native all-targets, wasm32-unknown-unknown, wasm32-wasip1 --features reference; fin-wasm wasm32 and all-targets; fin-errors.
- cargo check fin-compositor wasm32-wasip1: ok; CI's WASI test targets build (--no-run).
- node scripts/gates.mjs: all 57 passed.
