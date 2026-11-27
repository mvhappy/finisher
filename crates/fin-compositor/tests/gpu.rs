//! The wgpu compositor against the CPU reference (spec §13.3, T1), on the adapter `FIN_GPU`
//! picks (`auto`, `software`, `metal`, `dx12`, `vulkan`). Without one the tests print a notice
//! and pass; `FIN_REQUIRE_GPU=1` makes them fail instead. A case outside T1 writes the
//! reference, the GPU render and a diff to `<target>/fin-compositor-t1/<backend>/`.
//! `--nocapture` prints each case's measures and timings. Not on WASI (no wgpu there).

#![cfg(not(target_os = "wasi"))]
// Timings only: `Instant` is native here (clippy.toml keeps it out of the library, 6F Task 8).
#![allow(clippy::disallowed_methods)]

mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::chains::{identity_cases, inputs_case, multi_size_case, with_identity};
use common::pictures::{PictureCase, picture_cases};
use common::{COLOUR_CASES, Case, cases, write_png};
use fin_compositor::compare::{diff_image, passes, t1};
use fin_compositor::stages::testing::{BOXED, IDENTITY, NEAREST, ORIGINAL};
use fin_compositor::{AdapterChoice, Compositor, Gpu, GpuRequest, Stage, reference};
use fin_core::events::payloads::AdapterPick;

fn gpu() -> Option<Gpu> {
    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    match Gpu::new(choice) {
        Ok(g) => {
            eprintln!("gpu: {:?}", g.info());
            Some(g)
        }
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

fn out_dir(gpu: &Gpu) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target")));
    target.join("fin-compositor-t1").join(gpu.info().backend)
}

fn render(c: &mut Compositor, gpu: &Gpu, case: &Case) -> Vec<u8> {
    let mut src = case.patterns();
    let r = c.render(gpu, &case.plan, &mut src, case.size()).unwrap();
    assert!(
        r.rgba8.chunks(4).all(|p| p[3] == 255),
        "{}: opaque",
        case.name
    );
    r.rgba8
}

#[test]
fn every_corpus_case_is_within_t1_of_the_reference() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    let (mut cpu_total, mut gpu_total) = (Duration::ZERO, Duration::ZERO);
    for case in cases() {
        let t = Instant::now();
        let want = reference::render(&case.plan, &mut case.patterns(), case.size());
        let cpu = t.elapsed();
        // The first render of a case pays for pipelines and pool textures; time the second.
        let mut src = case.patterns();
        let first = c.render(&gpu, &case.plan, &mut src, case.size()).unwrap();
        let t = Instant::now();
        let got = c.render(&gpu, &case.plan, &mut src, case.size()).unwrap();
        let took = t.elapsed();
        assert_eq!(
            first.rgba8, got.rgba8,
            "{}: repeated renders agree",
            case.name
        );
        assert_eq!(
            got.skipped, want.skipped,
            "{}: the same layers left out",
            case.name
        );
        let m = t1(&want.rgba8, &got.rgba8);
        eprintln!(
            "{:<32} psnr {:>7.2} dB  max {:>2}  over2 {:.5}  cpu {:>7.1} ms  gpu {:>6.2} ms",
            case.name,
            m.psnr,
            m.max_abs,
            m.over_2,
            cpu.as_secs_f64() * 1e3,
            took.as_secs_f64() * 1e3
        );
        cpu_total += cpu;
        gpu_total += took;
        if !passes(&m) {
            let dir = out_dir(&gpu);
            std::fs::create_dir_all(&dir).unwrap();
            let dir = dir.to_str().unwrap();
            write_png(
                dir,
                &format!("{}-reference", case.name),
                case.size(),
                &want.rgba8,
            );
            write_png(dir, &format!("{}-gpu", case.name), case.size(), &got.rgba8);
            let diff = diff_image(&want.rgba8, &got.rgba8);
            write_png(dir, &format!("{}-diff", case.name), case.size(), &diff);
            failed.push((case.name.clone(), m));
        }
    }
    eprintln!(
        "total: cpu {:.1} ms, gpu {:.1} ms",
        cpu_total.as_secs_f64() * 1e3,
        gpu_total.as_secs_f64() * 1e3
    );
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?} (images in {})",
        gpu.info(),
        out_dir(&gpu).display()
    );
}

/// The tone mapping and gamut compression of `tonemap.wgsl` against `fin_media::colour::tonemap`
/// (spec §10.1, §13.2 T1 and T4): every wide-gamut and HDR case, from I420.
#[test]
fn gpu_tonemap_within_t1() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let all = cases();
    let mut failed = Vec::new();
    for name in COLOUR_CASES {
        let case = all.iter().find(|c| c.name == name).unwrap();
        let want = reference::render(&case.plan, &mut case.patterns(), case.size());
        let got = render(&mut c, &gpu, case);
        let m = t1(&want.rgba8, &got);
        eprintln!(
            "{name:<24} max |Δ| {:>2}  over2 {:.5}  psnr {:>6.2} dB",
            m.max_abs, m.over_2, m.psnr
        );
        if !passes(&m) {
            failed.push((name, m));
        }
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}

/// The fused fixed-function path and `blend.wgsl` give the same pictures for the modes both
/// can draw (`normal`, `screen`, `add`, crossfades of them).
#[test]
fn fixed_function_and_shader_blends_agree() {
    let Some(gpu) = gpu() else { return };
    let (mut fused, mut shader) = (Compositor::new(&gpu), Compositor::new(&gpu));
    shader.set_shader_blends(true);
    let names = [
        "blend-normal",
        "blend-screen",
        "blend-add",
        "two-tracks",
        "crossfade-0.5",
    ];
    let all = cases();
    for name in names {
        let case = all.iter().find(|c| c.name == name).unwrap();
        let (a, b) = (
            render(&mut fused, &gpu, case),
            render(&mut shader, &gpu, case),
        );
        let m = t1(&a, &b);
        assert!(passes(&m), "{name}: fused and shader blends differ: {m:?}");
    }
    assert!(
        fused
            .pipeline_stages()
            .iter()
            .all(|s| !matches!(s, Stage::Blend(_))),
        "the fused renders used no shader blend"
    );
    assert!(
        shader
            .pipeline_stages()
            .iter()
            .all(|s| !matches!(s, Stage::Layer(Some(_)))),
        "the shader renders used no fixed-function blend"
    );
}

/// `blend.wgsl` builds for every `MODE` on this backend: with the override substituted, FXC
/// (D3D12) refused `overlay` while Metal took it ("X3507: not all control paths return a
/// value"). Shader blends route all seven modes through it.
#[test]
fn every_blend_mode_builds_on_this_backend() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    c.set_shader_blends(true);
    let all = cases();
    for name in [
        "blend-normal",
        "blend-multiply",
        "blend-screen",
        "blend-overlay",
        "blend-add",
        "blend-darken",
        "blend-lighten",
    ] {
        let case = all.iter().find(|c| c.name == name).unwrap();
        if let Err(e) = c.render(&gpu, &case.plan, &mut case.patterns(), case.size()) {
            panic!("{name} on {:?}: {e:?}", gpu.info());
        }
    }
    let stages = c.pipeline_stages();
    for m in 0..7 {
        assert!(
            stages.contains(&Stage::Blend(m)),
            "Blend({m}) in {stages:?}"
        );
    }
}

/// The adapter is chosen from the enumerated list by a total order, so every open on one
/// machine lands on the same adapter (spec §5.2), and the report says how it was chosen.
#[test]
fn the_adapter_choice_is_stable() {
    let Some(first) = gpu() else { return };
    let choice = AdapterChoice::from_env().expect("FIN_GPU");
    let info = first.info();
    assert!(info.adapters_seen >= 1, "{info:?}");
    match choice {
        AdapterChoice::Software => {
            assert!(info.software, "{info:?}");
            assert_eq!(info.pick, AdapterPick::Software);
        }
        AdapterChoice::Backend(_) => assert_eq!(info.pick, AdapterPick::Forced),
        AdapterChoice::Auto if info.adapters_seen == 1 => {
            assert_eq!(info.pick, AdapterPick::OnlyOne)
        }
        AdapterChoice::Auto => {}
    }
    for _ in 0..3 {
        assert_eq!(Gpu::new(choice).expect("opened once").info(), info);
    }
}

/// Set in the processes [`parallel_opens_land_on_one_adapter`] starts: each opens once.
const OPEN_CHILD: &str = "FIN_TEST_GPU_OPEN_CHILD";

/// Eight opens at once from parallel processes, as twenty parallel looks open their workers'
/// devices: every one lands on the same (backend, vendor, device) and enumerated the same
/// adapters. Trivial on one adapter; on the reported Windows PC (an RX 9070 XT and a Radeon
/// iGPU) it is the check that no open lost the dGPU, with `FIN_REQUIRE_GPU=1` and
/// `FIN_GPU_ADAPTER` set or unset (`FIN_GPU_ADAPTER` is honoured as a worker honours it).
/// Processes, not threads: in one process `Gpu` opens one at a time (#287).
#[test]
fn parallel_opens_land_on_one_adapter() {
    let request = match GpuRequest::from_env() {
        Ok(r) => r,
        Err(e) => panic!("FIN_GPU / FIN_GPU_ADAPTER: {e}"),
    };
    if std::env::var_os(OPEN_CHILD).is_some() {
        let info = Gpu::open(request, false).expect("every parallel open finds its adapter");
        println!("adapter: {}", serde_json::to_string(&info.info()).unwrap());
        return;
    }
    if gpu().is_none() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let children: Vec<_> = (0..8)
        .map(|_| {
            std::process::Command::new(&exe)
                .args([
                    "parallel_opens_land_on_one_adapter",
                    "--exact",
                    "--nocapture",
                    "--test-threads=1",
                ])
                .env(OPEN_CHILD, "1")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .expect("the open's process starts")
        })
        .collect();
    let infos: Vec<fin_compositor::AdapterSummary> = children
        .into_iter()
        .map(|c| {
            let out = c.wait_with_output().unwrap();
            let log = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && log.contains("1 passed"), "{log}");
            let line = log
                .lines()
                .find_map(|l| l.split_once("adapter: ").map(|(_, j)| j));
            serde_json::from_str(line.unwrap_or_else(|| panic!("no adapter line: {log}"))).unwrap()
        })
        .collect();
    for info in &infos {
        eprintln!(
            "open: {} {:x}:{:x} adaptersSeen {} pick {:?} pinned {}",
            info.backend, info.vendor, info.device, info.adapters_seen, info.pick, info.pinned
        );
    }
    let id = |i: &fin_compositor::AdapterSummary| {
        (i.backend.clone(), i.vendor, i.device, i.adapters_seen)
    };
    for info in &infos[1..] {
        assert_eq!(id(info), id(&infos[0]), "{infos:#?}");
    }
    assert_eq!(infos[0].pinned, request.pin.is_some());
}

/// `FIN_GPU=auto` on Windows renders on D3D12, not on Vulkan (spec §5.2).
#[cfg(windows)]
#[test]
fn auto_is_d3d12_on_windows() {
    if AdapterChoice::from_env().expect("FIN_GPU") != AdapterChoice::Auto {
        return;
    }
    let Some(gpu) = gpu() else { return };
    assert_eq!(gpu.info().backend, "dx12", "{:?}", gpu.info());
}

#[test]
fn pipelines_are_created_once_per_stage_and_mode() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let all = cases();
    for case in &all {
        render(&mut c, &gpu, case);
    }
    let created = c.pipelines_created();
    let stages = c.pipeline_stages();
    assert_eq!(created, stages.len(), "no stage was built twice");
    // Ingest, mip, output, the layer pass fused with normal/screen/add or to a scratch
    // target, blend.wgsl for the seven modes, and a transition's closing mix.
    assert!(created <= 14, "{stages:?}");
    for s in [
        Stage::Ingest,
        Stage::Mip,
        Stage::Output,
        Stage::Layer(None),
        Stage::Blend(1),
    ] {
        assert!(stages.contains(&s), "{s:?} in {stages:?}");
    }
    for case in &all {
        render(&mut c, &gpu, case);
    }
    assert_eq!(
        c.pipelines_created(),
        created,
        "a second pass builds nothing"
    );
}

#[test]
fn the_texture_pool_does_not_grow_over_100_frames() {
    let Some(gpu) = gpu() else { return };
    let all = cases();
    for name in [
        "two-tracks",
        "blend-multiply",
        "dissolve-0.5",
        "minified-0.3",
    ] {
        let case = all.iter().find(|c| c.name == name).unwrap();
        let mut c = Compositor::new(&gpu);
        let first = render(&mut c, &gpu, case);
        let stats = c.pool_stats();
        assert!(stats.textures > 0);
        for _ in 0..100 {
            assert_eq!(render(&mut c, &gpu, case), first, "{name}");
        }
        assert_eq!(
            c.pool_stats(),
            stats,
            "{name}: the pool kept its first frame's set"
        );
    }
}

/// A transition's upper pair goes back to the pool when it closes (6D Task 12 review O1): k
/// transitions in one frame (one per track, opened and closed one after another) hold one
/// extra pair of full-frame targets, not k.
#[test]
fn transitions_in_one_frame_share_one_upper_pair() {
    use common::pictures::{Rasters, gradient, image_layer, opaque_ramp, plan};
    use common::transitions::transition_id;
    use fin_core::BlendMode;

    let Some(gpu) = gpu() else { return };
    let (w, h) = (64, 48);
    let rasters = || {
        let mut r = Rasters(Default::default());
        r.0.insert("ramp".into(), opaque_ramp(w, h));
        for i in 0..6 {
            r.0.insert(format!("g{i}"), gradient(40 + i * 3, 30 + i, i + 1));
        }
        r
    };
    let layers = |k: u32, with: bool| {
        let mut out = vec![image_layer(
            "base",
            "ramp",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )];
        for i in 0..k {
            for (j, role) in ["out", "in"].into_iter().enumerate() {
                let n = 2 * i + j as u32;
                let mut l = image_layer(
                    &format!("c{n}"),
                    &format!("g{n}"),
                    BlendMode::Normal,
                    0.9,
                    1.1,
                    [f64::from(n), -f64::from(n)],
                );
                l.transition =
                    with.then(|| transition_id(&format!("t{i}"), "dissolve", "linear", 0.4, role));
                out.push(l);
            }
        }
        out
    };
    let stats = |k, with| {
        let mut c = Compositor::new(&gpu);
        let p = plan(w, h, layers(k, with));
        c.render(&gpu, &p, &mut rasters(), fin_media::Size::new(w, h))
            .unwrap();
        c.pool_stats()
    };
    let pair = 2 * u64::from(w * h) * 8;
    for k in 1..=3 {
        let (t, plain) = (stats(k, true), stats(k, false));
        assert_eq!(
            (t.textures - plain.textures, t.bytes - plain.bytes),
            (2, pair),
            "{k} transitions: one upper pair ({t:?} against {plain:?})"
        );
    }
}

#[test]
fn a_lost_device_is_gpu_device_lost() {
    let Some(gpu) = gpu() else { return };
    let all = cases();
    let case = all.iter().find(|c| c.name == "single-clip").unwrap();
    let mut c = Compositor::new(&gpu);
    render(&mut c, &gpu, case);
    gpu.device().destroy();
    let err = c
        .render(&gpu, &case.plan, &mut case.patterns(), case.size())
        .unwrap_err();
    assert_eq!(err.code, "GPU_DEVICE_LOST", "{err:?}");
    // And it stays lost.
    let err = c
        .render(&gpu, &case.plan, &mut case.patterns(), case.size())
        .unwrap_err();
    assert_eq!(err.code, "GPU_DEVICE_LOST", "{err:?}");
}

/// Allocates 2D `rgba16float` textures of `w`×`h` until the adapter refuses one or
/// `budget` bytes are held; true if it refused.
fn fill(gpu: &Gpu, (w, h): (u32, u32), budget: &mut u64, held: &mut Vec<wgpu::Texture>) -> bool {
    let size = u64::from(w) * u64::from(h) * 8;
    while *budget >= size {
        let scope = gpu
            .device()
            .push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let t = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("fill"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        if pollster::block_on(scope.pop()).is_some() {
            return true;
        }
        held.push(t);
        *budget -= size;
    }
    false
}

/// A real allocation failure is `GPU_OUT_OF_MEMORY`, and the compositor renders again once
/// memory is back. Fills the adapter's memory with textures, at most `FIN_GPU_OOM_MIB` MiB:
/// run it where that is more than the adapter has, e.g. WARP in a process with a job memory
/// limit (Windows).
#[test]
#[ignore = "exhausts GPU memory: set FIN_GPU_OOM_MIB and cap the process"]
fn running_out_of_memory_is_gpu_out_of_memory() {
    let Some(gpu) = gpu() else { return };
    let mut budget: u64 = std::env::var("FIN_GPU_OOM_MIB")
        .expect("FIN_GPU_OOM_MIB")
        .parse::<u64>()
        .unwrap()
        << 20;
    let all = cases();
    let case = all.iter().find(|c| c.name == "two-tracks").unwrap();
    // The sources are made before memory runs out.
    let mut src = case.patterns();
    for l in &case.plan.layers {
        if l.source.is_some() {
            let _ = fin_compositor::SourceProvider::frame(&mut src, l);
        }
    }
    let mut held = Vec::new();
    let refused = fill(&gpu, (8192, 4096), &mut budget, &mut held)
        && fill(&gpu, (512, 512), &mut budget, &mut held);
    assert!(refused, "no allocation failed within FIN_GPU_OOM_MIB");
    eprintln!("held {} textures", held.len());
    let mut c = Compositor::new(&gpu);
    let err = c
        .render(&gpu, &case.plan, &mut src, case.size())
        .unwrap_err();
    assert_eq!(err.code, "GPU_OUT_OF_MEMORY", "{err:?}");
    eprintln!("{err:?}");
    drop(held);
    let want = reference::render(&case.plan, &mut case.patterns(), case.size());
    let got = c.render(&gpu, &case.plan, &mut src, case.size()).unwrap();
    assert!(passes(&t1(&want.rgba8, &got.rgba8)), "renders again after");
}

#[test]
fn an_empty_output_renders_nothing() {
    let Some(gpu) = gpu() else { return };
    let all = cases();
    let case = all.iter().find(|c| c.name == "single-clip").unwrap();
    let mut c = Compositor::new(&gpu);
    let r = c
        .render(
            &gpu,
            &case.plan,
            &mut case.patterns(),
            fin_media::Size::new(0, 0),
        )
        .unwrap();
    assert!(r.rgba8.is_empty() && r.skipped.is_empty());
}

/// One picture case on both compositors; `None` when within T1, else the measures.
fn picture_t1(
    c: &mut Compositor,
    gpu: &Gpu,
    case: &PictureCase,
) -> Option<fin_compositor::compare::T1> {
    let want = reference::render_with(&case.plan, &mut case.rasters.clone(), case.out, case.start);
    let got = c
        .render_with(
            gpu,
            &case.plan,
            &mut case.rasters.clone(),
            case.out,
            case.start,
        )
        .unwrap();
    assert_eq!(got.skipped, want.skipped, "{}", case.name);
    let m = t1(&want.rgba8, &got.rgba8);
    eprintln!(
        "{:<36} psnr {:>7.2} dB  max {:>2}  over2 {:.5}",
        case.name, m.psnr, m.max_abs, m.over_2
    );
    if passes(&m) {
        return None;
    }
    let dir = out_dir(gpu);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.to_str().unwrap();
    write_png(
        dir,
        &format!("{}-reference", case.name),
        case.out,
        &want.rgba8,
    );
    write_png(dir, &format!("{}-gpu", case.name), case.out, &got.rgba8);
    Some(m)
}

/// Premultiplied RGBA pictures (edges under minification, Display P3, alpha-0 texels) on the
/// GPU within T1 of the reference, from an opaque and a transparent start.
#[test]
fn rgba_picture_within_t1() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let failed: Vec<_> = picture_cases()
        .iter()
        .filter(|p| p.name.starts_with("rgba-"))
        .filter_map(|p| picture_t1(&mut c, &gpu, p).map(|m| (p.name.clone(), m)))
        .collect();
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
    assert!(c.pipeline_stages().contains(&Stage::IngestRgba));
}

/// Every blend mode, and a crossfade and a dissolve, over a half-transparent backdrop in a
/// transparent start (a group's, 6D Decision 4), fused and through `blend.wgsl`, within T1 of
/// the reference.
#[test]
fn transparent_backdrop_within_t1_each_mode() {
    let Some(gpu) = gpu() else { return };
    let mut failed = Vec::new();
    for shader in [false, true] {
        let mut c = Compositor::new(&gpu);
        c.set_shader_blends(shader);
        for p in picture_cases()
            .iter()
            .filter(|p| p.name.starts_with("transparent-backdrop-"))
        {
            if let Some(m) = picture_t1(&mut c, &gpu, p) {
                failed.push((p.name.clone(), shader, m));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}

/// A chain of one no-op stage on the GPU (6D Task 3): the layer is ingested, boxed down to its
/// processed level, copied through the stage's scratch target and boxed again, and renders
/// exactly what no chain renders (every corpus case, the picture cases, and layers at every
/// kind of level), within T1 of the reference.
#[test]
fn identity_stage_bit_exact_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    let mut check = |name: &str, want: &[u8], plain: &[u8], staged: &[u8]| {
        assert_eq!(staged, plain, "{name}: the identity changes nothing");
        let m = t1(want, staged);
        if !passes(&m) {
            failed.push((name.to_string(), m));
        }
    };
    for case in cases() {
        let want = reference::render(&case.plan, &mut case.patterns(), case.size());
        let plain = c
            .render(&gpu, &case.plan, &mut case.patterns(), case.size())
            .unwrap();
        let staged = with_identity(&case.plan);
        let got = c
            .render(&gpu, &staged, &mut case.patterns(), case.size())
            .unwrap();
        assert_eq!(got.skipped, want.skipped, "{}", case.name);
        check(&case.name, &want.rgba8, &plain.rgba8, &got.rgba8);
    }
    for p in picture_cases() {
        let want = reference::render_with(&p.plan, &mut p.rasters.clone(), p.out, p.start);
        let plain = c
            .render_with(&gpu, &p.plan, &mut p.rasters.clone(), p.out, p.start)
            .unwrap();
        let staged = with_identity(&p.plan);
        let got = c
            .render_with(&gpu, &staged, &mut p.rasters.clone(), p.out, p.start)
            .unwrap();
        check(&p.name, &want.rgba8, &plain.rgba8, &got.rgba8);
    }
    for (name, plan, rasters, out) in identity_cases() {
        let want = reference::render(&plan, &mut rasters.clone(), out);
        let plain = c.render(&gpu, &plan, &mut rasters.clone(), out).unwrap();
        let got = c
            .render(&gpu, &with_identity(&plan), &mut rasters.clone(), out)
            .unwrap();
        check(&name, &want.rgba8, &plain.rgba8, &got.rgba8);
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
    assert!(
        c.pipeline_stages()
            .iter()
            .any(|s| matches!(s, Stage::Effect(sh) if sh.entry == "fs_identity"))
    );
}

/// The stage inputs on the GPU (6D Task 3): the inputs stage's LUT (an `rgba16float` 3D
/// texture) and matte (`r8unorm`) at bindings 2 and 3, within T1 of the reference; each is an
/// upload from the texture pool (Task 16: the frame cap counts it), once per frame however many
/// passes read it (the matte: the inputs stage and the mask's alpha pass), and the pool makes
/// nothing new after the first frame.
#[test]
fn stage_inputs_within_t1() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let (plan, src, out, _) = inputs_case();
    let want = reference::render(&plan, &mut src.clone(), out);
    let mut created = Vec::new();
    for _ in 0..3 {
        let got = c.render(&gpu, &plan, &mut src.clone(), out).unwrap();
        assert_eq!(got.skipped, want.skipped);
        let m = t1(&want.rgba8, &got.rgba8);
        assert!(passes(&m), "outside T1 on {:?}: {m:?}", gpu.info());
        created.push(c.pool_stats().created);
    }
    assert_eq!(created[0], created[2], "nothing new after the first frame");
    assert!(
        c.pipeline_stages()
            .iter()
            .any(|s| matches!(s, Stage::Effect(sh) if sh.entry == "fs_inputs"))
    );
    // The LUT and the matte, once each a frame.
    assert_eq!(c.stage_inputs_uploaded(), 6);
}

/// Passes of other sizes on the GPU (6D Decision 8): a box-down pass, a pass at `Level(1)` and
/// a pass reading the chain's original picture, within T1 of the reference, and the boxed
/// chains within T1 of the box drawn plainly.
#[test]
fn multi_size_passes_within_t1() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    for (kinds, scale) in [
        &[BOXED][..],
        &[NEAREST],
        &[IDENTITY, BOXED],
        &[BOXED, BOXED],
        &[BOXED, ORIGINAL],
    ]
    .into_iter()
    .flat_map(|k| [(k, 1.3), (k, 0.35)])
    {
        let (staged, plain, rasters, out) = multi_size_case(kinds, scale);
        let want = reference::render(&staged, &mut rasters.clone(), out);
        let got = c.render(&gpu, &staged, &mut rasters.clone(), out).unwrap();
        assert_eq!(got.skipped, want.skipped, "{kinds:?}");
        let m = t1(&want.rgba8, &got.rgba8);
        if !passes(&m) {
            failed.push((format!("{kinds:?} at {scale}"), m));
        }
        if kinds.len() == 1 {
            let plain = c.render(&gpu, &plain, &mut rasters.clone(), out).unwrap();
            let m = t1(&plain.rgba8, &got.rgba8);
            if !passes(&m) {
                failed.push((format!("{kinds:?} at {scale} vs plain"), m));
            }
        }
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}

/// 6D Task 8: `fit: cover` and `fit: none` through the shared placement on the GPU, within T1
/// of the reference.
#[test]
fn fit_cover_within_t1() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let cases: Vec<_> = picture_cases()
        .into_iter()
        .filter(|p| p.name.starts_with("fit-"))
        .collect();
    assert_eq!(cases.len(), 2, "fit-cover and fit-none");
    let failed: Vec<_> = cases
        .iter()
        .filter_map(|p| picture_t1(&mut c, &gpu, p).map(|m| (p.name.clone(), m)))
        .collect();
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}

/// `Compositor::warm` (sp6 §26.7 answer 8) builds and draws with every pipeline a look, a proxy
/// or a thumbnail reaches with the default (fused) blends, so a driver's shader cache filled by
/// it holds them all; a second warm builds nothing.
#[test]
fn warm_reaches_every_pipeline() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let n = c.warm(&gpu).unwrap();
    let mut want = vec![
        Stage::Ingest,
        Stage::IngestNv12,
        Stage::IngestP010,
        Stage::Mip,
        Stage::Layer(None),
        Stage::Layer(Some(0)),
        Stage::Layer(Some(2)),
        Stage::Layer(Some(4)),
        Stage::Output,
        Stage::Scale,
        Stage::Luma,
        Stage::Chroma,
        Stage::Mix,
    ];
    // The shader modes (multiply, overlay, darken, lighten); the fused ones never reach
    // blend.wgsl outside `set_shader_blends`.
    want.extend([1, 3, 5, 6].map(Stage::Blend));
    // 6D: the RGBA ingest, the adjustment mix and each effect stage's passes (keyed by module
    // and entry).
    want.extend([
        Stage::IngestRgba,
        Stage::Adjust,
        Stage::AdjustMasked,
        Stage::BlendFrames,
        Stage::MipSingle,
    ]);
    let shader = |module, entry| fin_compositor::stages::StageShader {
        module,
        source: "",
        entry,
    };
    want.extend(
        [
            ("stage colour adjust", "fs_colour_adjust"),
            ("stage lut", "fs_lut"),
            ("stage blur", "fs_blur_h"),
            ("stage blur", "fs_blur_v"),
            ("stage matte", "fs_matte_apply"),
        ]
        .map(|(module, entry)| Stage::Effect(shader(module, entry))),
    );
    // A mask's single-value passes (Task 16 review O2): its alpha, choke, feather and an
    // adjustment layer's weight.
    want.extend(
        [
            ("stage matte", "fs_matte"),
            ("stage matte", "fs_matte_apply"),
            ("stage choke", "fs_choke_h"),
            ("stage choke", "fs_choke_v"),
            ("stage blur", "fs_blur_h"),
            ("stage blur", "fs_blur_v"),
        ]
        .map(|(module, entry)| Stage::EffectSingle(shader(module, entry))),
    );
    let stages = c.pipeline_stages();
    for s in &want {
        assert!(stages.contains(s), "{s:?} in {stages:?}");
    }
    assert_eq!(stages.len(), want.len(), "{stages:?}");
    assert_eq!(n, want.len());
    assert_eq!(c.warm(&gpu).unwrap(), want.len());
    assert_eq!(
        c.pipelines_created(),
        want.len(),
        "a second warm builds nothing"
    );
}

/// 6D owner decision 2026-11-15 on the GPU: two opaque clips never dip (the mean at 0.5 under
/// both curves, the lerp inside the window, A alone at 0 and B alone at the end), and every
/// pro-dissolve stack is within T1 of the reference and of `(1 − s)·A′ + s·B′`. Against the
/// GPU's own renders and the reference the check is strict T1, on gradient rasters for the
/// reference. Against the 8-bit oracles (`expected`, `mix`, built from flat 8-bit renders of
/// the sides) one LSB off everywhere is below T1's PSNR floor and unavoidable, so within 1 of
/// the want on every channel of every pixel counts as within T1 there.
#[test]
fn transitions_mix_both_sides_over_one_backdrop_gpu() {
    use common::transitions::{CURVES, END, KINDS, MID, SIZE, a_to_b, expected, mix, only};
    use common::transitions::{gradient_rasters, pro_cases, rasters};

    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut render = |p: &fin_core::eval::FramePlan, gradients: bool| {
        let mut r = if gradients {
            gradient_rasters()
        } else {
            rasters()
        };
        c.render(&gpu, p, &mut r, SIZE).unwrap().rgba8
    };
    let mut failed = Vec::new();
    let mut check = |what: String, got: &[u8], want: &[u8], oracle8: bool| {
        let m = t1(want, got);
        if !passes(&m) && !(oracle8 && m.max_abs <= 1) {
            failed.push((what, m));
        }
    };
    let (a, b) = (render(&only("a"), false), render(&only("b"), false));
    let n = (SIZE.width * SIZE.height) as usize;
    for kind in KINDS {
        for curve in CURVES {
            let case = format!("{kind} {curve}");
            let at = |p| a_to_b(kind, curve, p);
            check(format!("{case} at 0"), &render(&at(0.0), false), &a, false);
            check(
                format!("{case} at the end"),
                &render(&at(END), false),
                &b,
                false,
            );
            let mean = expected(kind, "linear", 0.5).repeat(n);
            let half = render(&at(0.5), false);
            check(format!("{case} at 0.5: no dip"), &half, &mean, true);
            for p in MID {
                let want = expected(kind, curve, p).repeat(n);
                check(
                    format!("{case} at {p}"),
                    &render(&at(p), false),
                    &want,
                    true,
                );
            }
        }
    }
    for p in pro_cases(&[0.0, 0.25, 0.5, 0.75, 1.0]) {
        let oracle = reference::render(&p.plan, &mut gradient_rasters(), SIZE).rgba8;
        let got = render(&p.plan, true);
        check(format!("{} (reference)", p.name), &got, &oracle, false);
        let got = render(&p.plan, false);
        let (sa, sb) = (render(&p.a, false), render(&p.b, false));
        let want = mix(p.kind, &sa, &sb, p.w());
        check(format!("{} (mix)", p.name), &got, &want, true);
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:?}",
        gpu.info()
    );
}

/// The pro rule on the GPU within strict T1 of the reference on the stacks `pro_cases` leaves
/// out (6D Task 12 review O3): two tracks' transitions open in one frame, sides blending with
/// `multiply`, `screen`, `overlay`, `add` and `lighten`, and both sides adjustment layers, from
/// an opaque and a transparent start, under both kinds and both curves.
#[test]
fn transition_blend_stacks_within_t1_gpu() {
    use common::transitions::{CURVES, KINDS, STACK_SIZE, blend_stacks, stack_rasters};
    use fin_compositor::Start;

    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let mut failed = Vec::new();
    for kind in KINDS {
        for curve in CURVES {
            for p in [0.0, 0.1, 0.3, 0.5, 0.8, 1.0] {
                for (name, plan) in blend_stacks(kind, curve, p) {
                    for start in [Start::OpaqueBlack, Start::Transparent] {
                        let want =
                            reference::render_with(&plan, &mut stack_rasters(), STACK_SIZE, start);
                        assert!(want.skipped.is_empty(), "{name}: {:?}", want.skipped);
                        let got = c
                            .render_with(&gpu, &plan, &mut stack_rasters(), STACK_SIZE, start)
                            .unwrap();
                        assert_eq!(got.skipped, want.skipped, "{name}");
                        let m = t1(&want.rgba8, &got.rgba8);
                        if !passes(&m) {
                            failed.push(format!("{name} {kind} {curve} at {p} {start:?}: {m:?}"));
                        }
                    }
                }
            }
        }
    }
    assert!(
        failed.is_empty(),
        "outside T1 on {:?}: {failed:#?}",
        gpu.info()
    );
}

/// Design D: a built-in with parameters draws as the built-in on the GPU too.
#[test]
fn a_builtin_transition_with_params_draws_as_the_builtin_gpu() {
    use common::transitions::{SIZE, a_to_b, rasters};
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let plain = a_to_b("dissolve", "linear", 0.5);
    let mut with = plain.clone();
    for l in &mut with.layers {
        let t = l.transition.as_mut().unwrap();
        t.params
            .insert("softness".into(), fin_core::ParamValue::Number(0.5));
    }
    let a = c.render(&gpu, &plain, &mut rasters(), SIZE).unwrap();
    let b = c.render(&gpu, &with, &mut rasters(), SIZE).unwrap();
    assert!(b.skipped.is_empty(), "{:?}", b.skipped);
    assert!(a.rgba8 == b.rgba8);
}
