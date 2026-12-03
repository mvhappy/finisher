//! Composite GPU time (sub-project 6 spec §14 "Preview composite", #860): where the device has
//! `TIMESTAMP_QUERY`, a frame drawn while timing is on is timed between two bracket passes
//! submitted around it, and the time (ms) is taken once its submission is done and its
//! readback lands; where it has none, turning timing on is refused with the reason. Off by default, and
//! off again nothing is timed. On the adapter `FIN_GPU` picks; without one the tests print a
//! notice and pass (`FIN_REQUIRE_GPU=1` fails instead). Not on WASI.

#![cfg(not(target_os = "wasi"))]

use crate::common;

use common::pictures::picture_cases;
use fin_compositor::testing::Driver;
use fin_compositor::wgpu;
use fin_compositor::{AdapterChoice, Compositor, Gpu};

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

/// Draws the first picture case onto a canvas-format texture `n` times, then lets every
/// readback land.
fn draw(gpu: &Gpu, c: &mut Compositor, n: usize) {
    let case = &picture_cases()[0];
    for _ in 0..n {
        c.render_onto_for_test(
            gpu,
            &case.plan,
            &mut case.rasters.clone(),
            case.out,
            wgpu::TextureFormat::Bgra8Unorm,
            Driver::Native,
        )
        .unwrap();
    }
}

/// Every time of the frames drawn: the work waited for, resolved by a take, its readback waited
/// for, taken again.
fn times(gpu: &Gpu, c: &mut Compositor) -> Vec<f64> {
    let mut out = Vec::new();
    for _ in 0..3 {
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        out.extend(c.take_gpu_times(gpu));
    }
    out
}

#[test]
fn composite_gpu_time_where_the_device_has_timestamps() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    // Off by default: nothing is timed.
    draw(&gpu, &mut c, 1);
    assert!(times(&gpu, &mut c).is_empty());
    let has = gpu
        .device()
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY);
    let on = c.set_gpu_timing(&gpu, true);
    if !has {
        assert_eq!(on, Err("noTimestampQuery"));
        draw(&gpu, &mut c, 1);
        assert!(times(&gpu, &mut c).is_empty());
        eprintln!("notice: the adapter has no TIMESTAMP_QUERY; only the refusal was checked");
        return;
    }
    assert_eq!(on, Ok(()));
    draw(&gpu, &mut c, 3);
    let got = times(&gpu, &mut c);
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(
        got.iter()
            .all(|t| t.is_finite() && *t > 0.0 && *t < 1_000.0),
        "{got:?}"
    );
    assert_eq!(c.gpu_untimed(), 0);
    // Taken once.
    assert!(times(&gpu, &mut c).is_empty());
    // Off again: nothing more is timed.
    assert_eq!(c.set_gpu_timing(&gpu, false), Ok(()));
    draw(&gpu, &mut c, 2);
    assert!(times(&gpu, &mut c).is_empty());
}

/// The first picture case drawn once, its bytes as stored.
fn bytes(gpu: &Gpu, c: &mut Compositor) -> Vec<u8> {
    let case = &picture_cases()[0];
    c.render_onto_for_test(
        gpu,
        &case.plan,
        &mut case.rasters.clone(),
        case.out,
        wgpu::TextureFormat::Bgra8Unorm,
        Driver::Native,
    )
    .unwrap()
    .0
}

#[test]
fn slots_are_reused_and_a_frame_with_none_free_is_drawn_untimed() {
    let Some(gpu) = gpu() else { return };
    if !gpu
        .device()
        .features()
        .contains(wgpu::Features::TIMESTAMP_QUERY)
    {
        eprintln!("notice: the adapter has no TIMESTAMP_QUERY, skipping");
        return;
    }
    let mut c = Compositor::new(&gpu);
    c.set_gpu_timing(&gpu, true).unwrap();
    // More frames than slots, each done before the next (the test driver waits on its
    // readback): every one is timed, the slots reused.
    draw(&gpu, &mut c, fin_compositor::GPU_TIMING_SLOTS + 2);
    assert_eq!(
        times(&gpu, &mut c).len(),
        fin_compositor::GPU_TIMING_SLOTS + 2
    );
    assert_eq!(c.gpu_untimed(), 0);
    // Every slot in flight: the next frames are drawn as an untimed frame is, counted untimed.
    let mut plain = Compositor::new(&gpu);
    let want = bytes(&gpu, &mut plain);
    assert_eq!(
        c.hold_gpu_timing_slots_for_test(),
        fin_compositor::GPU_TIMING_SLOTS
    );
    assert!(
        bytes(&gpu, &mut c) == want,
        "a frame with no slot free draws the same bytes"
    );
    assert!(bytes(&gpu, &mut c) == want);
    assert_eq!(c.gpu_untimed(), 2);
    assert!(times(&gpu, &mut c).is_empty());
}
