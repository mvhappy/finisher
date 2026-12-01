# sbx-876-metal-archive

Goal: #876 (7C Task 21) Finisher-owned read-only Metal shader archive for confined media workers; drop dirhelper and the user's Metal caches from the macOS worker profile.

## Status
- wgpu-hal 30.0.1 patched copy (third_party/wgpu-hal: archive.rs, load_shader naming, pipeline lookup).
- fin-compositor metal_archive (FIN_METAL_ARCHIVE use; record/save); tests/metal_archive.rs pass.
- Recording must be unconfined (Metal needs dirhelper + user's com.apple.gpuarchiver): finisherd runs `fin-workers media --metal-archive <file>` itself on macOS, validates, publishes read-only; keyed with the OS build.
- fin-sandbox: gpu_caches, macos::gpu_cache and dirhelper removed; golden updated; regen done.

## Next step
- Done: fin-sandbox 177/177, fin-workers self_sandbox_macos 10/10 + host_sandbox 6/6, shader-cache TS 27 (+1 skip).
- sandbox:suite; wider finisherd sandbox/media tests.
- e2e media scenarios (running), look p50/p95 at low load, #810 scrub budgets.
- Spec 7 §25.4 + READY comment; review (codex_o); land.

## Blockers/questions
- none

## Last verification
- metal_archive 2/2; cold look p50/p95 archive 132/273, unconfined 128/173, none 1802/1975 ms (load 16-31); denial log: no Metal cache access
