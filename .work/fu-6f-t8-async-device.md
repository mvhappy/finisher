# fu-6f-t8-async-device

## Goal
6F Task 8 (#148, task issue #802): one encode path, native (block_on) and wasm (async) drivers; `Gpu::open_web`, `Clock`, `read_async`, fin-wasm `Compositor` binding (`open`, `renderReadback`).

## Status
- Done and verified on integration a7883d907; ready to land except the wasm size budget.
- Main wasm 13,445,078 B vs budget 12,582,912 (12,552,321 B before this branch): L4 owns the fix (release profile, wasm-opt).

## Next step
- Coordinator lands after review once the budget fix is in; rebuild dist/wasm then.

## Blockers/questions
- Wasm size budget (wgpu linked live once the compositor is reachable from the exports).

## Last verification
- fin-compositor: every suite passes on lavapipe (memory.rs alone); web_api 3/3, byte comparison vs the before digests matched; reference.rs 24/24.
- cargo test -p fin-wasm: all pass. build-wasm node test: 14/14 (incl. wasm_compositor_exports_present).
- clippy -D warnings: fin-compositor native (lib and all-targets), wasm32; fin-wasm wasm32: clean.
- node scripts/gates.mjs: all 57 passed. build-wasm.mjs: fails on the size budget only.
