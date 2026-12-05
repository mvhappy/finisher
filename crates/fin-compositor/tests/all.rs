//! The integration tests of fin-compositor, one binary (#1047): a test binary per file recompiled
//! the same generics at opt-level 3 27 times. Every tests/*.rs is a module here or a [[test]] of
//! its own in Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "blur.rs"]
mod blur;
mod common;
#[path = "effects_colour.rs"]
mod effects_colour;
#[path = "export.rs"]
mod export;
#[path = "feed.rs"]
mod feed;
#[path = "formats.rs"]
mod formats;
#[path = "generator.rs"]
mod generator;
#[path = "gpu_timing.rs"]
mod gpu_timing;
#[path = "graphic.rs"]
mod graphic;
#[path = "lut.rs"]
mod lut;
#[path = "mask_list.rs"]
mod mask_list;
#[path = "memory.rs"]
mod memory;
#[path = "metal_archive.rs"]
mod metal_archive;
// The software-adapter oracle harness and its own tests (`--features oracle`, a lavapipe or WARP
// runner); tests/oracle/{mod,adapter,compare}.rs.
#[cfg(feature = "oracle")]
mod oracle;
#[path = "pack_transition_skips.rs"]
mod pack_transition_skips;
#[path = "perf.rs"]
mod perf;
#[path = "scale.rs"]
mod scale;
#[path = "scale_cpu.rs"]
mod scale_cpu;
#[path = "stages.rs"]
mod stages;
#[path = "texture_picture.rs"]
mod texture_picture;
#[path = "web_api.rs"]
mod web_api;
