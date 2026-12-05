//! The integration tests of fin-workers, one binary (#1047): a test binary per file recompiled the
//! same generics at opt-level 3 58 times. Every tests/*.rs is a module here or a [[test]] of its
//! own in Cargo.toml (scripts/check-test-binaries.mjs). Mod lines only.
#[path = "apple_aac_probe.rs"]
mod apple_aac_probe;
#[path = "codec_plugin.rs"]
mod codec_plugin;
#[path = "family_test.rs"]
mod family_test;
#[path = "hang_scale_hook.rs"]
mod hang_scale_hook;
#[path = "host_common.rs"]
mod host_common;
#[path = "host_memory.rs"]
mod host_memory;
#[path = "host_sandbox.rs"]
mod host_sandbox;
mod host_support;
#[path = "host_windows.rs"]
mod host_windows;
#[path = "large_source.rs"]
mod large_source;
#[path = "library_family.rs"]
mod library_family;
#[path = "library_probe.rs"]
mod library_probe;
#[path = "library_scan.rs"]
mod library_scan;
#[path = "media_avoid.rs"]
mod media_avoid;
#[path = "media_bound.rs"]
mod media_bound;
#[path = "media_captions.rs"]
mod media_captions;
#[path = "media_diag.rs"]
mod media_diag;
#[path = "media_diag_jobs.rs"]
mod media_diag_jobs;
#[path = "media_encoder_quality.rs"]
mod media_encoder_quality;
#[path = "media_frames.rs"]
mod media_frames;
#[path = "media_images.rs"]
mod media_images;
#[path = "media_listen.rs"]
mod media_listen;
#[path = "media_look.rs"]
mod media_look;
#[path = "media_look_blend.rs"]
mod media_look_blend;
#[path = "media_look_cancel.rs"]
mod media_look_cancel;
#[path = "media_lottie.rs"]
mod media_lottie;
#[path = "media_matte.rs"]
mod media_matte;
#[path = "media_mattes.rs"]
mod media_mattes;
#[path = "media_pcm.rs"]
mod media_pcm;
#[path = "media_preview_frames.rs"]
mod media_preview_frames;
#[path = "media_probe.rs"]
mod media_probe;
#[path = "media_probe_cap.rs"]
mod media_probe_cap;
#[path = "media_probe_deep.rs"]
mod media_probe_deep;
#[path = "media_proxy.rs"]
mod media_proxy;
#[path = "media_proxy_bench.rs"]
mod media_proxy_bench;
#[path = "media_relocate.rs"]
mod media_relocate;
#[path = "media_render.rs"]
mod media_render;
#[path = "media_render_a1.rs"]
mod media_render_a1;
#[path = "media_render_blend.rs"]
mod media_render_blend;
#[path = "media_render_layers.rs"]
mod media_render_layers;
#[path = "media_render_platform.rs"]
mod media_render_platform;
#[path = "media_render_t5.rs"]
mod media_render_t5;
#[path = "media_render_video.rs"]
mod media_render_video;
#[path = "media_sandbox.rs"]
mod media_sandbox;
mod media_support;
#[path = "media_svg_check.rs"]
mod media_svg_check;
#[path = "media_svgs.rs"]
mod media_svgs;
#[path = "media_template_check.rs"]
mod media_template_check;
#[path = "media_template_size_check.rs"]
mod media_template_size_check;
#[path = "media_thumbs.rs"]
mod media_thumbs;
#[path = "media_wave.rs"]
mod media_wave;
mod render_support;
#[path = "self_sandbox_linux.rs"]
mod self_sandbox_linux;
#[path = "self_sandbox_macos.rs"]
mod self_sandbox_macos;
mod support;
#[path = "warm_landlock.rs"]
mod warm_landlock;
