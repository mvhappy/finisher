//! The shared driver (6F Task 8, Decision 3): one encode path, a native driver that blocks and
//! a wasm one that awaits. Natively, `render`/`render_with` are what they were byte for byte
//! (`render_api_unchanged_on_native`), and the split error scopes report what the single
//! `scoped` call did (`scopes_record_then_finish_same_errors`). Not on WASI (no wgpu there).

#![cfg(not(target_os = "wasi"))]

mod common;

use std::fmt::Write as _;

use common::cases;
use common::pictures::picture_cases;
use fin_compositor::testing::{Driver, Injected};
use fin_compositor::{AdapterChoice, Compositor, Gpu, Start};

fn gpu() -> Option<Gpu> {
    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    match Gpu::new(choice) {
        Ok(g) => Some(g),
        Err(e) => {
            assert!(
                std::env::var("FIN_REQUIRE_GPU").as_deref() != Ok("1"),
                "FIN_REQUIRE_GPU=1 but there is no adapter for {choice:?}: {e}"
            );
            eprintln!("notice: no GPU adapter for {choice:?}, skipping ({e})");
            None
        }
    }
}

/// One line per render (`name blake3`) of the T1 corpus and the picture cases on this adapter.
fn digests(gpu: &Gpu) -> String {
    let mut c = Compositor::new(gpu);
    let mut lines = String::new();
    for case in cases() {
        let r = c
            .render(gpu, &case.plan, &mut case.patterns(), case.size())
            .unwrap();
        let _ = writeln!(lines, "{} {}", case.name, blake3::hash(&r.rgba8).to_hex());
    }
    for case in picture_cases() {
        let r = c
            .render_with(
                gpu,
                &case.plan,
                &mut case.rasters.clone(),
                case.out,
                case.start,
            )
            .unwrap();
        let _ = writeln!(lines, "{} {}", case.name, blake3::hash(&r.rgba8).to_hex());
    }
    lines
}

/// The GPU renders of the T1 corpus are byte for byte what the tree before the split drew on
/// the same adapter. GPU bytes are T1, not T0 (they differ between drivers), so no digest is
/// committed: `FIN_T1_BYTES=<file>` compares against that file, which must exist (a missing one
/// fails, so a mistyped path cannot pass); `FIN_T1_BYTES_WRITE=1` writes it instead (run so on
/// the tree before a driver change). Without `FIN_T1_BYTES`, the digests are only checked to
/// repeat.
#[test]
fn render_api_unchanged_on_native() {
    let Some(gpu) = gpu() else { return };
    let got = digests(&gpu);
    assert_eq!(got, digests(&gpu), "repeated renders agree");
    let Some(path) = std::env::var_os("FIN_T1_BYTES") else {
        eprintln!("notice: FIN_T1_BYTES unset, no before/after comparison");
        return;
    };
    if std::env::var("FIN_T1_BYTES_WRITE").as_deref() == Ok("1") {
        std::fs::write(&path, &got).unwrap();
        eprintln!("notice: wrote {} digests to {path:?}", got.lines().count());
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!("FIN_T1_BYTES={path:?} cannot be read ({e}); FIN_T1_BYTES_WRITE=1 writes it")
    });
    assert_eq!(got, want, "the renders changed against {path:?}");
}

/// The wasm driver's path (the encode, the scopes awaited, `read_async`) driven to completion
/// natively draws what the native driver draws, byte for byte.
#[test]
fn the_async_driver_renders_what_the_native_one_does() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    for case in cases() {
        let native = c
            .render(&gpu, &case.plan, &mut case.patterns(), case.size())
            .unwrap();
        let driven = c
            .render_driven(
                &gpu,
                &case.plan,
                &mut case.patterns(),
                case.size(),
                Start::OpaqueBlack,
                Driver::Async,
            )
            .unwrap();
        assert_eq!(native.rgba8, driven.rgba8, "{}", case.name);
        assert_eq!(native.skipped, driven.skipped, "{}", case.name);
    }
}

/// What the old single `scoped` call answered, from the errors its scopes caught: a lost
/// device, then out of memory, then internal, then validation, then the frame's own answer.
fn expected(inject: &[Injected], real_validation: bool) -> Option<(&'static str, &'static str)> {
    if inject.contains(&Injected::OutOfMemory) {
        Some(("GPU_OUT_OF_MEMORY", ""))
    } else if inject.contains(&Injected::Internal) {
        Some(("INTERNAL", "internal"))
    } else if real_validation || inject.contains(&Injected::Validation) {
        Some(("INTERNAL", "validation"))
    } else {
        None
    }
}

/// Validation, out-of-memory and internal errors (injected through the `testing` hook, and a
/// real validation error the frame raises) give the same codes in the same order through the
/// split path (`record`, the scopes popped, `finish`); the frame's pooled texture shows `finish`
/// clearing the pool after anything but `INTERNAL`. The async driver is checked end to end by
/// `the_async_driver_renders_what_the_native_one_does`.
#[test]
fn scopes_record_then_finish_same_errors() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let kinds = [
        Injected::OutOfMemory,
        Injected::Internal,
        Injected::Validation,
    ];
    let out = fin_media::Size::new(16, 16);
    {
        for mask in 0..8u32 {
            let inject: Vec<Injected> = (0..3)
                .filter(|i| mask & (1 << i) != 0)
                .map(|i| kinds[i])
                .collect();
            for real in [false, true] {
                let got = c.frame_for_test(&gpu, out, &inject, |device| {
                    if real {
                        // A zero-sized texture is a validation error.
                        let _ = device.create_texture(&wgpu::TextureDescriptor {
                            label: Some("invalid"),
                            size: wgpu::Extent3d {
                                width: 0,
                                height: 0,
                                depth_or_array_layers: 1,
                            },
                            mip_level_count: 1,
                            sample_count: 1,
                            dimension: wgpu::TextureDimension::D2,
                            format: wgpu::TextureFormat::Rgba8Unorm,
                            usage: wgpu::TextureUsages::TEXTURE_BINDING,
                            view_formats: &[],
                        });
                    }
                    Ok(())
                });
                let what = format!("{inject:?} real validation {real}");
                // The frame took a pooled texture: kept after success or INTERNAL, dropped
                // after anything else.
                let kept = c.pool_stats().textures;
                match (expected(&inject, real), got) {
                    (None, Ok(())) => assert!(kept > 0, "{what}: the pool keeps its texture"),
                    (Some((code, gpu_kind)), Err(e)) => {
                        assert_eq!(e.code, code, "{what}: {e:?}");
                        if !gpu_kind.is_empty() {
                            assert_eq!(e.details["gpu"], gpu_kind, "{what}: {e:?}");
                        }
                        if code == "INTERNAL" {
                            assert!(kept > 0, "{what}: INTERNAL keeps the pool");
                        } else {
                            assert_eq!(kept, 0, "{what}: the pool is cleared");
                        }
                    }
                    (want, got) => panic!("{what}: wanted {want:?}, got {got:?}"),
                }
            }
        }
        // The frame's own answer when no scope caught anything.
        let own = c.frame_for_test(&gpu, out, &[], |_| {
            Err(fin_core::CoreError::new("MEDIA_LIMIT", "the frame's own"))
        });
        assert_eq!(own.unwrap_err().code, "MEDIA_LIMIT");
        // Any scope error wins over it.
        let over = c.frame_for_test(&gpu, out, &[Injected::Validation], |_| {
            Err(fin_core::CoreError::new("MEDIA_LIMIT", "the frame's own"))
        });
        assert_eq!(over.unwrap_err().code, "INTERNAL");
    }
    // And the compositor still renders afterwards.
    let all = cases();
    let case = all.iter().find(|c| c.name == "single-clip").unwrap();
    c.render(&gpu, &case.plan, &mut case.patterns(), case.size())
        .unwrap();
}
