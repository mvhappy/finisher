# sbx-876-metal-archive

Goal: #876 (7C Task 21) Finisher-owned read-only Metal shader archive for confined media workers; drop dirhelper and the user's Metal caches from the macOS worker profile.

## Status
- wgpu-hal 30.0.1 patched copy (third_party/wgpu-hal: archive.rs, load_shader naming, pipeline lookup).
- fin-compositor metal_archive (FIN_METAL_ARCHIVE use; record/save); tests/metal_archive.rs pass.
- media.shaderCache records on macOS (FIN_METAL_ARCHIVE_OUT); finisherd shader-cache(-metal).ts publishes, keyed with the OS build.
- fin-sandbox: gpu_caches, macos::gpu_cache and dirhelper removed; golden updated; regen done.

## Next step
- Run fin-sandbox suite, sandbox:suite, fin-workers macOS suites, finisherd shader-cache tests (add macOS cases).
- Denial-log check, e2e media scenarios, look p50/p95 + #810 scrub budgets.
- Spec 7 §25.4 + READY comment; review (codex_o); land.

## Blockers/questions
- none

## Last verification
- cargo test -p fin-compositor --test metal_archive: 2/2 (M4)
