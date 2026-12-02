//! Finisher's Metal shader archive (7C Task 21, #876; `fin_compositor::metal_archive`): an
//! archive recorded over `Compositor::warm` lets a fresh device build every one of those
//! pipelines without a compile (each stage's function from the archive's library, each
//! pipeline's binary from the archive), and the file is never written by the device that uses
//! it; an archive without those pipelines, or a file that is not one, only misses.
#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};

use fin_compositor::{AdapterChoice, Compositor, Gpu, wgpu};

fn open() -> Option<Gpu> {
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

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fin-metal-archive-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Opens `path` on `gpu`; `false` (the test skips) only on a paravirtual GPU, which writes binary
/// archives `newLibraryWithURL` refuses ("Invalid library file": GitHub's macOS runners, a VM's
/// "Apple Paravirtual device"), so Finisher keeps none there (`fin-workers`' recorder checks
/// it, #876, #228). Any other device must read back what it wrote.
fn reads_back(gpu: &Gpu, path: &Path) -> bool {
    match gpu.use_metal_archive(path) {
        Ok(()) => true,
        Err(e) => {
            let name = gpu.info().name;
            assert!(
                name.contains("Paravirtual"),
                "{name} cannot open the archive it wrote: {e}"
            );
            eprintln!(
                "notice: {name} cannot open its own Metal archive as a library ({e}); skipping"
            );
            false
        }
    }
}

/// Records `Compositor::warm`'s pipelines into `path`; returns how many it built.
fn record(path: &Path) -> Option<usize> {
    let gpu = open()?;
    gpu.record_metal_archive().unwrap();
    let mut c = Compositor::new(&gpu);
    let n = c.warm(&gpu).unwrap();
    let s = gpu.metal_archive_stats().unwrap();
    assert_eq!(s.pipelines_recorded, n, "{s:?}");
    assert_eq!(s.pipelines_compiled, n, "each compiled once: {s:?}");
    assert_eq!(s.pipelines_found, 0, "{s:?}");
    assert_eq!(s.functions_found, 0, "{s:?}");
    gpu.save_metal_archive(path).unwrap();
    Some(n)
}

#[test]
fn a_recorded_archive_builds_every_warm_pipeline_without_a_compile() {
    let dir = scratch("hit");
    let path = dir.join("metal.archive");
    let Some(n) = record(&path) else { return };
    let bytes = std::fs::read(&path).unwrap();

    let gpu = open().unwrap();
    if !reads_back(&gpu, &path) {
        return;
    }
    let mut c = Compositor::new(&gpu);
    assert_eq!(c.warm(&gpu).unwrap(), n);
    let s = gpu.metal_archive_stats().unwrap();
    assert_eq!(
        s.functions_compiled, 0,
        "every stage function from the library: {s:?}"
    );
    assert_eq!(
        s.pipelines_compiled, 0,
        "every pipeline binary from the archive: {s:?}"
    );
    assert_eq!(s.pipelines_found, n, "{s:?}");
    assert!(
        s.functions_found >= n,
        "a vertex and a fragment function a pipeline: {s:?}"
    );
    assert_eq!(s.pipelines_recorded, 0, "{s:?}");
    drop(c);
    drop(gpu);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        bytes,
        "the device that uses it never writes it"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// One pipeline that is not the compositor's, built on `gpu`.
fn foreign_pipeline(gpu: &Gpu) {
    let d = gpu.device();
    let m = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            "@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f \
             { return vec4f(f32(i), 0.0, 0.0, 1.0); }\n\
             @fragment fn fs() -> @location(0) vec4f { return vec4f(0.25); }"
                .into(),
        ),
    });
    let _ = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState {
            module: &m,
            entry_point: Some("vs"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &m,
            entry_point: Some("fs"),
            targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
            compilation_options: Default::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
}

#[test]
fn an_archive_without_the_pipelines_only_misses() {
    let dir = scratch("miss");
    let foreign = dir.join("foreign.archive");
    let Some(gpu) = open() else { return };
    gpu.record_metal_archive().unwrap();
    foreign_pipeline(&gpu);
    gpu.save_metal_archive(&foreign).unwrap();
    drop(gpu);

    let gpu = open().unwrap();
    if !reads_back(&gpu, &foreign) {
        return;
    }
    let mut c = Compositor::new(&gpu);
    let n = c.warm(&gpu).unwrap();
    let s = gpu.metal_archive_stats().unwrap();
    assert_eq!(s.functions_found, 0, "{s:?}");
    assert_eq!(s.pipelines_found, 0, "{s:?}");
    assert_eq!(s.pipelines_compiled, n, "{s:?}");
    assert!(s.functions_compiled >= n, "{s:?}");
    drop(c);
    drop(gpu);

    let junk = dir.join("junk.archive");
    std::fs::write(&junk, b"not an archive").unwrap();
    let gpu = open().unwrap();
    assert!(gpu.use_metal_archive(&junk).is_err());
    assert!(gpu.use_metal_archive(&dir.join("absent")).is_err());
    assert!(gpu.metal_archive_stats().is_none());
    let mut c = Compositor::new(&gpu);
    assert!(c.warm(&gpu).unwrap() > 0, "and draws without one");
    std::fs::remove_dir_all(dir).unwrap();
}
