# fu-6f-t8-async-device

## Goal
6F Task 8 (#148): one encode path, native (block_on) and wasm (async) drivers; `Gpu::open_web`, `Clock`, `read_async`, fin-wasm `Compositor` binding (`open`, `renderReadback`).

## Status
- Code committed (refactor(compositor) commit); integration merged (a7883d907).
- BLOCKED: main wasm 13,438,188 B vs budget 12,582,912 (before: 12,552,321). Coordinator settles with L4.

## Next step
- After the budget decision: Node `wasm_compositor_exports_present` + "Compositor" in `main_build_instantiates`' exact list.
- Run remaining fin-compositor suites (memory, reference, web_api with FIN_T1_BYTES, rest); fin-wasm tests; fin-wasm wasm32 clippy; gates.
- As-built note under Task 8 in the 6F plan; rebuild dist/wasm.

## Blockers/questions
- Wasm size budget (wgpu now linked live: compositor reachable from exports).

## Last verification
- fin-compositor clippy native --all-targets and wasm32: clean (pre-merge).
- fin-compositor tests pre-merge: 18 suites ok, run cut at 30 min in memory.rs.
- Fail-first on pristine HEAD: clippy Instant::now at gpu.rs:214, scale/gpu.rs:82; web_api compile errors.
