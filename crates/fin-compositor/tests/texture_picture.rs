//! Texture pictures and the canvas output (6F Task 9, Decisions 4, 5): a picture already on the
//! GPU (`Picture::Texture`: a `VideoFrame` copied by `copyExternalImageToTexture`, a Lottie
//! frame written by `writeTexture`) is ingested as an `Rgba` picture is, without the upload, and
//! premultiplied in the shader when it is straight; a frame drawn onto a `bgra8unorm` or
//! `rgba8unorm` surface is the `rgba8unorm` output, swizzled. On the adapter `FIN_GPU` picks;
//! without one the tests print a notice and pass (`FIN_REQUIRE_GPU=1` fails instead). Not on WASI.

#![cfg(not(target_os = "wasi"))]

use crate::common;

use std::collections::BTreeMap;

use common::pictures::{PictureCase, Rasters, image_layer, picture_cases, plan, premultiply};
use fin_compositor::compare::{passes, t1};
use fin_compositor::testing::Driver;
use fin_compositor::wgpu;
use fin_compositor::{
    AdapterChoice, Compositor, Gpu, LayerIssue, Picture, PictureProvider, RgbaColour, Stage, Start,
    TexturePicture, reference,
};
use fin_core::BlendMode;
use fin_core::eval::Layer;
use fin_media::Size;
use serde_json::json;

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

/// A texture as `lottie/upload.ts` makes one (`rgba8unorm`, `COPY_DST | TEXTURE_BINDING`),
/// holding `data` (tight rows) as one `writeTexture` writes it.
fn texture_of(gpu: &Gpu, size: Size, data: &[u8]) -> wgpu::Texture {
    let extent = wgpu::Extent3d {
        width: size.width,
        height: size.height,
        depth_or_array_layers: 1,
    };
    let t = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("test picture"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    gpu.queue().write_texture(
        t.as_image_copy(),
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * size.width),
            rows_per_image: Some(size.height),
        },
        extent,
    );
    t
}

/// Pictures on the GPU by asset id, with their colour and alpha mode.
struct Textures(BTreeMap<String, (wgpu::Texture, Size, RgbaColour, bool)>);

impl Textures {
    /// Each raster of `r` uploaded as it is, `premultiplied` as said.
    fn of(gpu: &Gpu, r: &Rasters, premultiplied: bool) -> Textures {
        Textures(
            r.0.iter()
                .map(|(k, r)| {
                    let t = texture_of(gpu, r.size, &r.data);
                    (k.clone(), (t, r.size, r.colour, premultiplied))
                })
                .collect(),
        )
    }
}

impl PictureProvider for Textures {
    fn picture(&mut self, l: &Layer) -> Result<Picture<'_>, LayerIssue> {
        let asset = &l.source.as_ref().expect("image layers have a source").asset;
        let Some((texture, size, colour, premultiplied)) = self.0.get(asset) else {
            return Err(LayerIssue {
                code: "ORIGINALS_MISSING".into(),
                details: json!({ "asset": asset }),
            });
        };
        Ok(Picture::Texture(TexturePicture {
            texture,
            size: *size,
            display: *size,
            colour: *colour,
            premultiplied: *premultiplied,
        }))
    }
}

/// Every picture case (premultiplied edges under minification, Display P3, alpha-0 texels, the
/// blend modes and transitions over a transparent backdrop): the same premultiplied bytes as an
/// `Rgba` picture and as a texture made beforehand give identical output, through either driver.
#[test]
fn texture_picture_equals_rgba_picture() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let cases = picture_cases();
    assert!(cases.len() > 10, "the picture corpus");
    for case in cases {
        let want = c
            .render_with(
                &gpu,
                &case.plan,
                &mut case.rasters.clone(),
                case.out,
                case.start,
            )
            .unwrap();
        for driver in [Driver::Native, Driver::Async] {
            let mut tex = Textures::of(&gpu, &case.rasters, true);
            let got = c
                .render_driven(&gpu, &case.plan, &mut tex, case.out, case.start, driver)
                .unwrap();
            assert_eq!(got.skipped, want.skipped, "{} {driver:?}", case.name);
            assert!(
                got.rgba8 == want.rgba8,
                "{} {driver:?}: bytes differ",
                case.name
            );
        }
    }
}

/// A straight (un-premultiplied) colour gradient with an alpha ramp from transparent to opaque,
/// as dotlottie-web's raw buffer is, and the same picture premultiplied as native does it
/// (`round(c·a/255)`, 6F Decision 20).
fn straight_and_premultiplied(w: u32, h: u32, seed: u32) -> (Vec<u8>, Vec<u8>) {
    let (mut s, mut p) = (Vec::new(), Vec::new());
    for y in 0..h {
        for x in 0..w {
            let a = ((x + y) * 255 / (w + h - 2).max(1)) as u8;
            let c = [
                ((x * 9 + seed * 31) % 256) as u8,
                ((y * 13 + seed * 17) % 256) as u8,
                (((x ^ y) * 5 + seed * 11) % 256) as u8,
            ];
            s.extend(c);
            s.push(a);
            p.extend(c.map(|c| premultiply(c, a)));
            p.push(a);
        }
    }
    (s, p)
}

/// The Lottie path (Task 17's hand-off): a straight RGBA8 frame written into a texture as it is
/// and handed over as `premultiplied: false` is premultiplied in the shader, in float, where
/// native premultiplies to 8 bits; it is within T1 of the CPU reference of the natively
/// premultiplied raster, scaled, placed and blended. Lottie frames are sRGB, the contract. A
/// straight Display P3 picture is measured and printed, not held to T1: the reference converts
/// the colour it recovers by un-premultiplying the 8-bit copy, whose error grows as alpha falls
/// and is bent by the gamut conversion (max 6 codes measured on lavapipe), where the shader
/// converts the exact straight colour; it is held to the looser 48 dB.
#[test]
fn straight_texture_picture_within_t1_of_the_reference() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    for (colour, name) in [
        (RgbaColour::Rec709Encoded, "srgb"),
        (RgbaColour::DisplayP3Encoded, "p3"),
    ] {
        for (scale, start) in [(1.0, Start::OpaqueBlack), (0.43, Start::Transparent)] {
            let size = Size::new(61, 37);
            let (straight, pre) = straight_and_premultiplied(size.width, size.height, 5);
            let rasters = Rasters(BTreeMap::from([(
                "lottie".into(),
                common::pictures::Raster {
                    size,
                    data: pre,
                    colour,
                },
            )]));
            let layers = vec![
                image_layer("base", "lottie", BlendMode::Normal, 0.6, 1.2, [0.0, 0.0]),
                image_layer("top", "lottie", BlendMode::Screen, 0.9, scale, [4.5, -2.0]),
            ];
            let p = plan(80, 48, layers);
            let out = Size::new(80, 48);
            let want = reference::render_with(&p, &mut rasters.clone(), out, start);
            let t = texture_of(&gpu, size, &straight);
            let mut tex = Textures(BTreeMap::from([(
                "lottie".into(),
                (t, size, colour, false),
            )]));
            let got = c.render_with(&gpu, &p, &mut tex, out, start).unwrap();
            assert_eq!(got.skipped, want.skipped);
            let m = t1(&want.rgba8, &got.rgba8);
            eprintln!(
                "straight {name} scale {scale}: psnr {:.2} dB  max {}  over2 {:.5}",
                m.psnr, m.max_abs, m.over_2
            );
            if colour == RgbaColour::Rec709Encoded {
                assert!(
                    passes(&m),
                    "straight {name} scale {scale}: outside T1 {m:?}"
                );
            } else {
                assert!(m.psnr >= 48.0, "straight {name} scale {scale}: {m:?}");
            }
        }
    }
}

/// A texture picture whose size is not its texture's, or whose texture is not `rgba8unorm`, is
/// the layer's `UNSUPPORTED_PIXEL_FORMAT` skip, as an unreadable raster is.
#[test]
fn texture_picture_unreadable_is_skipped() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let size = Size::new(8, 8);
    let t = texture_of(&gpu, size, &[255; 256]);
    let p = plan(
        8,
        8,
        vec![image_layer(
            "i1",
            "a",
            BlendMode::Normal,
            1.0,
            1.0,
            [0.0, 0.0],
        )],
    );
    let mut tex = Textures(BTreeMap::from([(
        "a".into(),
        (t, Size::new(9, 8), RgbaColour::Rec709Encoded, true),
    )]));
    let got = c.render(&gpu, &p, &mut tex, size).unwrap();
    assert_eq!(got.skipped.len(), 1, "{:?}", got.skipped);
    assert_eq!(got.skipped[0].code, "UNSUPPORTED_PIXEL_FORMAT");
    assert_eq!(got.skipped[0].details["format"], "texture");
}

/// Decision 5: the output pass onto a canvas's surface texture. Onto `rgba8unorm` it writes the
/// bytes `render` reads back; onto `bgra8unorm` (the preferred format on most platforms) the same
/// values, stored blue first. Every picture case, through either driver.
#[test]
fn bgra_surface_equals_rgba_output_swizzled() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    for case in picture_cases() {
        let PictureCase {
            name, plan, out, ..
        } = &case;
        let want = c
            .render_with(
                &gpu,
                plan,
                &mut case.rasters.clone(),
                *out,
                Start::OpaqueBlack,
            )
            .unwrap();
        let swizzled: Vec<u8> = want
            .rgba8
            .chunks(4)
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        for driver in [Driver::Native, Driver::Async] {
            for (format, bytes) in [
                (wgpu::TextureFormat::Rgba8Unorm, &want.rgba8),
                (wgpu::TextureFormat::Bgra8Unorm, &swizzled),
            ] {
                let (got, report) = c
                    .render_onto_for_test(
                        &gpu,
                        plan,
                        &mut case.rasters.clone(),
                        *out,
                        format,
                        driver,
                    )
                    .unwrap();
                assert_eq!(report.size, *out, "{name}");
                assert_eq!(report.skipped, want.skipped, "{name} {format:?} {driver:?}");
                assert!(&got == bytes, "{name} {format:?} {driver:?}: bytes differ");
            }
        }
    }
}

/// A surface of another format is refused before anything is drawn.
#[test]
fn surface_of_another_format_refused() {
    let Some(gpu) = gpu() else { return };
    let mut c = Compositor::new(&gpu);
    let case = &picture_cases()[0];
    let e = c
        .render_onto_for_test(
            &gpu,
            &case.plan,
            &mut case.rasters.clone(),
            case.out,
            wgpu::TextureFormat::Rgba16Float,
            Driver::Native,
        )
        .unwrap_err();
    assert_eq!(e.code, "INVALID_ARGUMENT");
    assert_eq!(e.details["field"], "target");
}

/// `Compositor::warm_web` builds and draws with every pipeline the browser's player reaches: the
/// render pipelines `warm` builds for a look (no proxy or thumbnail scales: the browser makes
/// none), the straight-alpha texture ingest, the readback output and the canvas's output pass of
/// its format; a second warm builds nothing.
#[test]
fn warm_reaches_every_pipeline_on_web() {
    let Some(gpu) = gpu() else { return };
    for (format, surface) in [
        (wgpu::TextureFormat::Bgra8Unorm, Stage::OutputBgra),
        (wgpu::TextureFormat::Rgba8Unorm, Stage::Output),
    ] {
        let mut native = Compositor::new(&gpu);
        native.warm(&gpu).unwrap();
        let mut want: Vec<Stage> = native
            .pipeline_stages()
            .into_iter()
            .filter(|s| !matches!(s, Stage::Scale | Stage::Luma | Stage::Chroma))
            .collect();
        want.push(Stage::IngestStraight);
        if surface != Stage::Output {
            want.push(surface);
        }
        let mut c = Compositor::new(&gpu);
        let n = pollster::block_on(c.warm_web(&gpu, format)).unwrap();
        let mut stages = c.pipeline_stages();
        let key = |s: &Stage| format!("{s:?}");
        stages.sort_by_key(key);
        want.sort_by_key(key);
        assert_eq!(stages, want, "{format:?}");
        assert_eq!(n, want.len());
        assert_eq!(pollster::block_on(c.warm_web(&gpu, format)).unwrap(), n);
        assert_eq!(c.pipelines_created(), n, "a second warm builds nothing");
    }
}
