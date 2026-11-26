//! `Compositor::scale_nv12`'s dispatch on a CPU adapter, and the benchmark.

use std::time::Instant;

use fin_compositor::scale::cpu::{half_nv12, half_nv12_threads};
use fin_compositor::{AdapterChoice, Compositor, Gpu};

use super::*;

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

/// `got` within T1 of the reference's scale of `src`.
fn gpu_within_t1(name: &str, src: &SourceFrame, out: Size, got: &Nv12Frame) {
    let want = scale_nv12(src, out);
    for (plane, (max, m)) in ["y", "uv"].into_iter().zip(compare(&want, got)) {
        eprintln!("{name} {plane}: max |Δ| {max}, PSNR {:.1} dB", m.psnr);
        assert!(passes(&m), "{name} {plane}: {m:?}");
    }
}

#[test]
fn a_software_adapter_halves_on_the_cpu_and_scales_the_rest_on_the_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let p = pattern(7, 1920, 1080, 11);
    let (i420, nv12) = (Planes::i420(&p, 0), Planes::nv12(&p));
    let out = Size::new(960, 540);
    if !gpu.info().software {
        eprintln!(
            "notice: {} is not a CPU adapter: every scale is on the GPU",
            gpu.info().name
        );
        assert!(!c.scales_on_cpu(&gpu, &i420.source(ColourTags::BT709), out));
        return;
    }
    // The qualifying shape: the CPU path's bytes, from I420 and NV12 alike.
    for planes in [&i420, &nv12] {
        let src = planes.source(ColourTags::BT709);
        assert!(c.scales_on_cpu(&gpu, &src, out), "{:?}", planes.format);
        let got = c.scale_nv12(&gpu, &src, out).unwrap();
        assert_eq!(
            Some(&got),
            half_nv12(&src, out).as_ref(),
            "{:?}",
            planes.format
        );
        gpu_within_t1("cpu 1920x1080", &src, out, &got);
    }
    // The GPU path for the same shape when the CPU path is off: still within T1.
    c.set_cpu_scale(false);
    let src = i420.source(ColourTags::BT709);
    assert!(!c.scales_on_cpu(&gpu, &src, out));
    let on_gpu = c.scale_nv12(&gpu, &src, out).unwrap();
    gpu_within_t1("gpu 1920x1080", &src, out, &on_gpu);
    c.set_cpu_scale(true);

    // Every other shape is the GPU path's (within T1 of the reference).
    let small = pattern(2, 128, 72, 4);
    let (si420, sp010) = (Planes::i420(&small, 0), Planes::p010(&small));
    for (name, out, planes, colour) in refused(&small, &si420, &sp010) {
        let src = planes.source(colour);
        assert!(!c.scales_on_cpu(&gpu, &src, out), "{name}");
        let got = c.scale_nv12(&gpu, &src, out).unwrap();
        gpu_within_t1(name, &src, out, &got);
    }
    let src = si420.source(ColourTags::BT709);
    let half = Size::new(64, 36);
    for (name, src) in [
        (
            "rotation",
            SourceFrame {
                rotation: Rotation::R270,
                ..src
            },
        ),
        (
            "pixel aspect",
            SourceFrame {
                pixel_aspect: Rational::new(8, 9).unwrap(),
                ..src
            },
        ),
        (
            "display size",
            SourceFrame {
                display: Some(Size::new(96, 72)),
                ..src
            },
        ),
    ] {
        assert!(!c.scales_on_cpu(&gpu, &src, half), "{name}");
        let got = c.scale_nv12(&gpu, &src, half).unwrap();
        gpu_within_t1(name, &src, half, &got);
    }

    // `check_scale`'s errors come first, as on the GPU path.
    let e = c
        .scale_nv12(
            &gpu,
            &SourceFrame {
                format: PixelFormat::I422,
                ..src
            },
            half,
        )
        .unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_PIXEL_FORMAT");
    let tiny = Planes::i420(&noise(2, 2, 1), 0);
    let e = c
        .scale_nv12(&gpu, &tiny.source(ColourTags::BT709), Size::new(1, 1))
        .unwrap_err();
    assert_eq!(e.code, "INVALID_OP");
    let short = SourceFrame {
        planes: [&si420.planes[0][..100], &si420.planes[1], &si420.planes[2]],
        ..src
    };
    let e = c.scale_nv12(&gpu, &short, half).unwrap_err();
    assert_eq!(e.code, "UNSUPPORTED_PIXEL_FORMAT");
}

/// The median milliseconds of `runs` calls of `f`.
fn median_ms(runs: usize, mut f: impl FnMut()) -> f64 {
    let mut ms: Vec<f64> = (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    ms[runs / 2]
}

/// `cargo test --release -p fin-compositor --test scale_cpu -- --ignored --nocapture`:
/// ms/frame for 1080p → 540 on the CPU path (1, 2, 4 and all threads), the reference and the
/// GPU path (`FIN_GPU`; lavapipe under `FIN_GPU=software`).
#[test]
#[ignore = "a benchmark: run it in release by name"]
fn bench_1080p_to_540() {
    let p = pattern(3, 1920, 1080, 5);
    let planes = Planes::i420(&p, 0);
    let src = planes.source(ColourTags::BT709);
    let out = Size::new(960, 540);
    let all = std::thread::available_parallelism().map_or(1, |n| n.get());
    for threads in [1, 2, 4, all] {
        let ms = median_ms(41, || {
            half_nv12_threads(&src, out, threads).unwrap();
        });
        eprintln!("cpu path, {threads} threads: {ms:.2} ms/frame");
    }
    let ms = median_ms(5, || {
        scale_nv12(&src, out);
    });
    eprintln!("reference: {ms:.2} ms/frame");
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    c.set_cpu_scale(false);
    let ms = median_ms(21, || {
        c.scale_nv12(&gpu, &src, out).unwrap();
    });
    eprintln!(
        "gpu path on {} ({:?}): {ms:.2} ms/frame",
        gpu.info().name,
        gpu.info().backend
    );
    c.set_cpu_scale(true);
    let ms = median_ms(41, || {
        c.scale_nv12(&gpu, &src, out).unwrap();
    });
    eprintln!("scale_nv12 as dispatched: {ms:.2} ms/frame");
}
