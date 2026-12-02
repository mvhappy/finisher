# Finisher patches to `wgpu-hal`

Each is marked in the source with `Finisher's patch`. Tests: `crates/fin-compositor/tests/metal_archive.rs`
(a recorded archive builds every warm pipeline without a compile; an archive without them, a
file that is not one or a missing file only misses) and `crates/fin-workers/tests/self_sandbox_macos.rs`
(`a_confined_media_worker_uses_finishers_metal_archive_and_not_the_users_cache`).

1. **A Metal shader archive** (`src/metal/archive.rs`, new). One file that is both an
   `MTLLibrary` and an `MTLBinaryArchive`, which is what Metal writes when a binary archive is
   serialised: it holds each added function's AIR and each pipeline's GPU binary, and
   `newLibraryWithURL` opens it as a library. `metal::Device` gains `record_shader_archive`,
   `save_shader_archive`, `use_shader_archive` and `shader_archive_stats`, and a
   `shader_archive` field (`src/metal/mod.rs`, both `Device` constructors).
2. **Stage functions named by their source** (`src/metal/device.rs`, `load_shader`). With an
   archive set, the entry point is renamed `fin_<128-bit FNV-1a of the MSL naga wrote and the
   language version>` and the MSL written again under that name, so one archive holds every
   module's `fs_main` apart and a changed source never matches. In use, a function found in
   the archive's library is taken from it and nothing is compiled; otherwise the source is
   compiled as upstream does.
3. **Pipelines through the archive** (`src/metal/device.rs`, `create_render_pipeline`'s
   standard path and `create_compute_pipeline`). Recording, each descriptor is added to the
   archive before the pipeline is created. In use, the descriptor names the archive and the
   pipeline is first created with `FailOnBinaryArchiveMiss`; on a miss it is created again as
   upstream does (a GPU compile from the function's AIR). Mesh pipelines are untouched.
