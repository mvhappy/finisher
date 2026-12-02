//! 6D's layers in `media.render` (6E Task 19): an export draws every layer kind a look draws,
//! through the same `Pictures` over the originals only, and refuses what a look draws anyway and
//! reports.
//!
//! - `t5_layers_corpus`: one project holding each kind 6D draws from files (a clip graded by a
//!   `.cube` LUT, a PNG with alpha masked by a matte asset, a nested group holding a Lottie
//!   template and an SVG, an adjustment layer with `colorAdjust`), exported with `av1-web`;
//!   every decoded frame is within T5 (PSNR ≥ 38 dB over Y, U and V; SSIM ≥ 0.97 on luma) of the
//!   CPU reference's frame of the same plan over the worker's own pictures (`--replay --reference`
//!   on a look of the same job directory, every frame time), placed by the worker's frame
//!   function (`letterbox::frame_nv12`); the look skips nothing and the export warns of nothing.
//!   Captions are the reel's (`scripts/e2e`), which pins their fonts.
//! - `matte_missing_refuses_export`: a matte whose original is gone is drawn unmasked by a look
//!   (`MATTE_MISSING`, `drawn`) and refused by the export with `MATTE_MISSING {item, matte}`.
//! - `lut_invalid_refuses`: a `.cube` that does not parse fails the export `LUT_INVALID`.
//! - `template_size_class_asked_of_the_host`: a template whose listed verdicts stop below the
//!   class its export raster needs is asked of the host once (`media.templateSizeCheck`): drawn
//!   on a pass, the export fails `TEMPLATE_INVALID {side}` on a refusal and `TEMPLATE_UNCHECKED
//!   {reason: sizeUnchecked}` when the host has no verdict to give.
//!
//! GPU tests pick the adapter with `FIN_GPU` and skip without one unless `FIN_REQUIRE_GPU=1`.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::render_support;
use crate::support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use fin_compositor::letterbox;
use fin_core::eval::eval_frame;
use fin_core::{
    Asset, AssetKind, AssetLocation, Effect, ImageInfo, Item, ItemBody, LottieInfo, LutInfo, Mask,
    ParamValue, Project, Rational, Resolution, Timeline, Track, TrackKind, VideoInfo, new_project,
};
use fin_jobs::{HostMsg, JobError};
use fin_media::Size;
use fin_media::export::fit::{fit_inside, output_size};
use fin_media::jobs::render::RenderResult;
use fin_media::jobs::{
    InputName, JobSnapshot, LookParams, LookResult, MANIFEST_VERSION, ManifestAsset, ManifestFonts,
    PlanSample, RenderManifest, RenderParams, SVG_CHECKS_FILE, SVG_CHECKS_VERSION, SvgChecked,
    SvgChecks, TEMPLATE_CHECKS_FILE, TEMPLATE_CHECKS_VERSION, TemplateChecked, TemplateChecks,
    TemplateSizeRefusal,
};
use fin_media::quality::{psnr_nv12, ssim_luma};
use fin_media::testing::Yuv420;
use media_support::{gpu_or_skip, plan_hash, read_png, worker_env};
use render_support::{KIND, av1_clip, each_frame, params, q, range};
use serde_json::{Value, json};
use support::{Job, Run, binding, bound_file, no_calls, spawn_with, write_manifest};

const T5_PSNR: f64 = 38.0;
const T5_SSIM: f64 = 0.97;
const SIZE: Size = Size::new(320, 180);
const FRAMES: u32 = 30;

/// A 100 × 100 rounded square centred on `(cx, cy)` in `colour` (`[r, g, b, a]`).
fn square(cx: u32, cy: u32, colour: &str) -> Value {
    let text = format!(
        r#"{{"ty":4,"ip":0,"op":30,"st":0,"sr":1,
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[{cx},{cy},0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "shapes":[{{"ty":"gr","it":[
            {{"ty":"rc","d":1,"p":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":20}}}},
            {{"ty":"fl","c":{{"a":0,"k":{colour}}},"o":{{"a":0,"k":100}},"r":1}},
            {{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},
              "r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}]}}]}}"#
    );
    serde_json::from_str(&text).unwrap()
}

/// A 300 × 100, 30 fps template of two squares.
fn template() -> Value {
    json!({
        "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 300, "h": 100, "assets": [],
        "layers": [square(60, 50, "[1,0.5,0,1]"), square(230, 50, "[0,0.4,1,1]")],
    })
}

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32" viewBox="0 0 64 32"><rect x="2" y="2" width="60" height="28" rx="6" fill="#20c060"/><circle cx="32" cy="16" r="10" fill="#ffffff"/></svg>"##;

/// A 4³ `.cube` that warms the picture (red raised, blue lowered).
fn cube() -> String {
    let mut s = String::from("TITLE \"warm\"\nLUT_3D_SIZE 4\n");
    for b in 0..4 {
        for g in 0..4 {
            for r in 0..4 {
                let v = |i: u32| f64::from(i) / 3.0;
                s.push_str(&format!(
                    "{:.6} {:.6} {:.6}\n",
                    (v(r) * 0.9 + 0.1).min(1.0),
                    v(g),
                    v(b) * 0.85
                ));
            }
        }
    }
    s
}

/// A 64 × 48 RGBA PNG: a hue gradient with an alpha ramp from 40 % to opaque.
fn png() -> Vec<u8> {
    let (w, h) = (64u32, 48u32);
    let mut data = Vec::new();
    for y in 0..h {
        for x in 0..w {
            data.extend([(x * 4) as u8, (y * 5) as u8, 200, (100 + y * 3) as u8]);
        }
    }
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&data).unwrap();
    out
}

/// Frame `i` of the clip: a luma ramp that moves with `i`, chroma tinted.
fn ramp(i: u32) -> Yuv420 {
    let (w, h) = (SIZE.width as usize, SIZE.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let y = (0..h)
        .flat_map(|r| {
            (0..w).map(move |c| (32 + (c * 160 / w) + r / 4 + i as usize * 2).min(235) as u8)
        })
        .collect();
    Yuv420 {
        width: SIZE.width,
        height: SIZE.height,
        y,
        u: vec![110; cw * ch],
        v: vec![150; cw * ch],
    }
}

/// The matte: its left 60 % white, the rest black.
fn half(_: u32) -> Yuv420 {
    let (w, h) = (SIZE.width as usize, SIZE.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let y = (0..h)
        .flat_map(|_| (0..w).map(move |c| if c * 10 < w * 6 { 235 } else { 16 }))
        .collect();
    Yuv420 {
        width: SIZE.width,
        height: SIZE.height,
        y,
        u: vec![128; cw * ch],
        v: vec![128; cw * ch],
    }
}

fn asset(id: &str, kind: AssetKind, path: &Path) -> Asset {
    Asset {
        id: id.into(),
        kind,
        location: AssetLocation::legacy(path.to_str().unwrap()),
        fingerprint: format!("fp-{id}"),
        content_hash: None,
        bin: None,
        duration: None,
        video: None,
        audio: None,
        image: None,
        lottie: None,
        font: None,
        lut: None,
    }
}

fn track(id: &str, items: Vec<Item>) -> Track {
    let mut t = Track::new(id, TrackKind::Video, id.to_uppercase());
    t.items = items;
    t
}

fn timeline(id: &str, tracks: Vec<Track>) -> Timeline {
    Timeline {
        id: id.into(),
        name: id.into(),
        rate: Rational::from_int(30),
        resolution: Resolution {
            width: SIZE.width,
            height: SIZE.height,
        },
        markers: Vec::new(),
        tracks,
    }
}

fn effect(id: &str, kind: &str, params: &[(&str, ParamValue)]) -> Effect {
    Effect {
        id: id.into(),
        kind: kind.into(),
        enabled: true,
        params: params
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect(),
    }
}

/// The layers project and its files.
struct Fx {
    _dir: tempfile::TempDir,
    p: Project,
    files: BTreeMap<String, PathBuf>,
}

impl Fx {
    /// The project; `graphic_scale` scales the Lottie graphic.
    fn new(graphic_scale: f64) -> Fx {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        av1_clip(&at("clip.mp4"), SIZE, q("30"), FRAMES, ramp);
        av1_clip(&at("matte.mp4"), SIZE, q("30"), FRAMES, half);
        std::fs::write(at("logo.png"), png()).unwrap();
        std::fs::write(at("warm.cube"), cube()).unwrap();
        std::fs::write(at("icon.svg"), SVG).unwrap();
        fin_probe::fixtures::write_dotlottie(&at("title.lottie"), &template(), true);
        let one = Rational::from_int(1);
        let video = Some(VideoInfo::coded(
            SIZE.width,
            SIZE.height,
            Rational::from_int(30),
        ));
        let mut assets = vec![
            Asset {
                duration: Some(one),
                video: video.clone(),
                ..asset("a1", AssetKind::Media, &at("clip.mp4"))
            },
            Asset {
                duration: Some(one),
                video,
                ..asset("m1", AssetKind::Matte, &at("matte.mp4"))
            },
            Asset {
                image: Some(ImageInfo {
                    width: 64,
                    height: 48,
                }),
                ..asset("i1", AssetKind::Image, &at("logo.png"))
            },
            Asset {
                lut: Some(LutInfo { size: 4 }),
                ..asset("l1", AssetKind::Lut, &at("warm.cube"))
            },
            Asset {
                image: Some(ImageInfo {
                    width: 64,
                    height: 32,
                }),
                ..asset("s1", AssetKind::Svg, &at("icon.svg"))
            },
        ];
        assets.push(Asset {
            duration: Some(one),
            lottie: Some(LottieInfo {
                width: 300,
                height: 100,
                rate: Rational::from_int(30),
                duration: one,
                slots: Vec::new(),
                fonts: Vec::new(),
            }),
            ..asset("g1", AssetKind::LottieTemplate, &at("title.lottie"))
        });
        let zero = Rational::zero();
        let mut clip = Item::new(
            "c1",
            zero,
            one,
            ItemBody::Clip {
                asset: "a1".into(),
                source_in: zero,
                speed: one,
            },
        );
        clip.common.effects = vec![effect(
            "fx1",
            "lut",
            &[("asset", ParamValue::Asset { asset: "l1".into() })],
        )];
        let mut logo = Item::new("im1", zero, one, ItemBody::Image { asset: "i1".into() });
        logo.common.transform.scale = [2.0, 2.0];
        logo.common.mask = Some(Mask {
            matte: "m1".into(),
            feather: 0.0,
            choke: 0.0,
            invert: false,
        });
        let mut graphic = Item::new(
            "gr1",
            zero,
            one,
            ItemBody::Graphic {
                asset: "g1".into(),
                slots: BTreeMap::new(),
                source_in: zero,
            },
        );
        graphic.common.transform.scale = [graphic_scale, graphic_scale];
        graphic.common.transform.position = [0.0, -40.0];
        let mut svg = Item::new("sv1", zero, one, ItemBody::Image { asset: "s1".into() });
        svg.common.transform.scale = [0.4, 0.4];
        svg.common.transform.position = [0.0, 50.0];
        let nested = Item::new(
            "n1",
            zero,
            one,
            ItemBody::Nested {
                timeline: "tl2".into(),
                source_in: zero,
            },
        );
        let mut adjust = Item::new("adj1", zero, one, ItemBody::Adjustment {});
        adjust.common.effects = vec![effect(
            "fx2",
            "colorAdjust",
            &[
                ("saturation", ParamValue::Number(1.4)),
                ("exposure", ParamValue::Number(0.2)),
            ],
        )];
        let mut p = new_project("p1".into(), "Layers".into(), Rational::from_int(30)).unwrap();
        p.timelines = vec![
            timeline(
                "tl1",
                vec![
                    track("v1", vec![clip]),
                    track("v2", vec![logo]),
                    track("v3", vec![nested]),
                    track("v4", vec![adjust]),
                ],
            ),
            timeline(
                "tl2",
                vec![track("w1", vec![graphic]), track("w2", vec![svg])],
            ),
        ];
        let files = assets
            .iter()
            .map(|a| (a.id.clone(), PathBuf::from(&a.location.path)))
            .collect();
        p.assets = assets.into_iter().map(|a| (a.id.clone(), a)).collect();
        Fx {
            _dir: dir,
            p,
            files,
        }
    }

    /// A job directory over the project: the snapshot, the manifest (each asset of its kind,
    /// read from its original, no proxy) and the bound originals but `unbound`, and the checks
    /// listed: the SVG's, and the template's up to the class `template_side`.
    fn job(&self, unbound: &[&str], template_side: u32) -> Job {
        let job = Job::new();
        let snapshot = JobSnapshot {
            branch: "main".into(),
            rev: 1,
            project: self.p.clone(),
        };
        std::fs::write(
            job.path("in/snapshot.json"),
            serde_json::to_vec(&snapshot).unwrap(),
        )
        .unwrap();
        let assets = self
            .p
            .assets
            .values()
            .map(|a| ManifestAsset {
                asset: a.id.clone(),
                kind: a.kind,
                fingerprint: a.fingerprint.clone(),
                input: InputName::asset(&a.id).unwrap(),
                proxies: Vec::new(),
            })
            .collect();
        let manifest = RenderManifest {
            version: MANIFEST_VERSION,
            assets,
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        };
        // An unbound asset's original is gone (`absent`, as the materialiser binds a missing file).
        let b = binding(self.files.iter().map(|(id, f)| {
            let bound = if unbound.contains(&id.as_str()) {
                fin_media::jobs::Bound::absent(Some("missing"))
            } else {
                bound_file(f)
            };
            (InputName::asset(id).unwrap(), bound)
        }));
        write_manifest(&job, &manifest, &b);
        let blake3 = |id: &str| {
            blake3::hash(&std::fs::read(&self.files[id]).unwrap())
                .to_hex()
                .to_string()
        };
        let svgs = SvgChecks {
            version: SVG_CHECKS_VERSION,
            checks: vec![SvgChecked {
                fingerprint: "fp-s1".into(),
                blake3: blake3("s1"),
                raster: fin_graphics::svg::largest_raster(Size::new(64, 32)),
                faces: Vec::new(),
                faces_refused: None,
            }],
        };
        std::fs::write(
            job.path(SVG_CHECKS_FILE),
            serde_json::to_vec(&svgs).unwrap(),
        )
        .unwrap();
        let templates = TemplateChecks {
            version: TEMPLATE_CHECKS_VERSION,
            checks: vec![TemplateChecked {
                fingerprint: "fp-g1".into(),
                blake3: blake3("g1"),
                side: template_side,
                refused: None,
            }],
        };
        std::fs::write(
            job.path(TEMPLATE_CHECKS_FILE),
            serde_json::to_vec(&templates).unwrap(),
        )
        .unwrap();
        job
    }

    fn render_params(&self) -> RenderParams {
        params(&self.p, "av1-web", Rational::zero(), Rational::from_int(1))
    }
}

const GRANTS: [&str; 5] = [
    "in/snapshot.json",
    "in/manifest.json",
    SVG_CHECKS_FILE,
    TEMPLATE_CHECKS_FILE,
    "out/",
];

/// `media.render` once on a fresh worker, its host calls answered by `reply`.
fn render(
    job: &Job,
    p: &RenderParams,
    reply: impl FnMut(&str, &Value) -> Result<Value, JobError>,
) -> Run {
    let mut w = spawn_with(&["media"], &worker_env());
    w.hello();
    w.send(&HostMsg::Start(job.start(
        KIND,
        serde_json::to_value(p).unwrap(),
        &GRANTS,
    )));
    w.drive(reply)
}

/// The look of `fx` at `times` drawn by the CPU reference over the worker's own pictures
/// (`--replay --reference` of a look job directory with the same inputs): each frame's RGBA.
fn reference_frames(fx: &Fx, times: &[Rational]) -> (LookResult, Vec<Vec<u8>>) {
    let job = fx.job(&[], 8192);
    let params = LookParams {
        timeline: "tl1".into(),
        at: times.to_vec(),
        size: Some(SIZE),
        plan_samples: times
            .iter()
            .map(|&at| PlanSample {
                at,
                blake3: plan_hash(&eval_frame(&fx.p, "tl1", at, None).unwrap()),
            })
            .collect(),
        out_name: "look".into(),
        project_id: None,
        branch: None,
        rev: None,
        out_dir: None,
        originals: true,
    };
    std::fs::write(
        job.path("in/params.json"),
        serde_json::to_vec(&params).unwrap(),
    )
    .unwrap();
    let out = std::process::Command::new(support::BIN)
        .args(["media", "--replay", job.dir.path().to_str().unwrap()])
        .args(["--originals-anywhere", "--reference", "--trust-checks"])
        .env_clear()
        .envs(worker_env())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let res: LookResult = serde_json::from_value(answer["result"].clone()).unwrap();
    let frames = res
        .frames
        .iter()
        .map(|f| read_png(&job.path(&format!("out/{}", f.file))).1)
        .collect();
    (res, frames)
}

fn grey(y: &[u8]) -> Vec<u8> {
    y.iter().flat_map(|v| [*v, *v, *v, 255]).collect()
}

#[test]
fn t5_layers_corpus() {
    if !gpu_or_skip("t5_layers_corpus") {
        return;
    }
    let fx = Fx::new(0.5);
    let p = fx.render_params();
    let job = fx.job(&[], 8192);
    let run = render(&job, &p, no_calls);
    let r: RenderResult = serde_json::from_value(run.result().clone()).unwrap();
    // Nothing skipped or warned: every kind was drawn (the project has no audio: silence).
    let warned: Vec<&str> = r
        .report
        .warnings
        .iter()
        .map(|w| w.code.as_str())
        .filter(|c| *c != "LOUDNESS_TARGET_UNREACHABLE")
        .collect();
    assert!(warned.is_empty(), "{:?}", r.report.warnings);
    let rg = range(&fx.p, p.from, p.to);
    let times: Vec<Rational> = (0..rg.frames).map(|n| rg.frame_time(n).unwrap()).collect();
    let (look, refs) = reference_frames(&fx, &times);
    assert!(
        look.skipped.is_empty(),
        "the reference look skipped {:?}",
        look.skipped
    );
    let timeline = SIZE;
    let vp = fit_inside(timeline, output_size(&p.template, timeline).unwrap());
    let (mut worst_psnr, mut worst_ssim) = (f64::INFINITY, f64::INFINITY);
    let n = each_frame(&job.path("out/export.mp4"), |i, got| {
        let want = letterbox::frame_nv12(&refs[i], vp.picture(), &vp);
        let psnr = psnr_nv12(got.size, &got.y, &got.uv, &want.y, &want.uv);
        let ssim = ssim_luma(&grey(&got.y), &grey(&want.y), got.size.width);
        assert!(
            psnr >= T5_PSNR && ssim >= T5_SSIM,
            "frame {i}: PSNR {psnr:.2} dB, SSIM {ssim:.4}"
        );
        worst_psnr = worst_psnr.min(psnr);
        worst_ssim = worst_ssim.min(ssim);
    });
    assert_eq!(n as u64, rg.frames);
    eprintln!("T5 layers: {n} frames, worst PSNR {worst_psnr:.2} dB, worst SSIM {worst_ssim:.4}");
}

#[test]
fn matte_missing_refuses_export() {
    if !gpu_or_skip("matte_missing_refuses_export") {
        return;
    }
    let fx = Fx::new(0.5);
    // A look draws the logo unmasked and says so.
    let look = {
        let job = fx.job(&["m1"], 8192);
        let at = Rational::zero();
        let params = LookParams {
            timeline: "tl1".into(),
            at: vec![at],
            size: Some(SIZE),
            plan_samples: vec![PlanSample {
                at,
                blake3: plan_hash(&eval_frame(&fx.p, "tl1", at, None).unwrap()),
            }],
            out_name: "look".into(),
            project_id: None,
            branch: None,
            rev: None,
            out_dir: None,
            originals: true,
        };
        let mut w = spawn_with(&["media"], &worker_env());
        w.hello();
        w.send(&HostMsg::Start(job.start(
            "media.look",
            serde_json::to_value(&params).unwrap(),
            &GRANTS,
        )));
        let res: LookResult = serde_json::from_value(w.drive(no_calls).result().clone()).unwrap();
        res
    };
    let skip = look
        .skipped
        .iter()
        .find(|s| s.code == "MATTE_MISSING")
        .expect("the look reports the matte");
    assert!(skip.drawn, "a look draws the layer unmasked");
    // The export refuses it.
    let run = render(&fx.job(&["m1"], 8192), &fx.render_params(), no_calls);
    let e = run.error();
    assert_eq!(e.code, "MATTE_MISSING", "{e:?}");
    assert_eq!(
        (&e.details["item"], &e.details["matte"]),
        (&json!("im1"), &json!("m1")),
        "{e:?}"
    );
}

#[test]
fn lut_invalid_refuses() {
    if !gpu_or_skip("lut_invalid_refuses") {
        return;
    }
    let fx = Fx::new(0.5);
    std::fs::write(&fx.files["l1"], "LUT_3D_SIZE 4\nnot a number\n").unwrap();
    let run = render(&fx.job(&[], 8192), &fx.render_params(), no_calls);
    let e = run.error();
    assert_eq!(e.code, "LUT_INVALID", "{e:?}");
    assert_eq!(e.details["items"][0]["item"], json!("c1"), "{e:?}");
}

#[test]
fn template_size_class_asked_of_the_host() {
    if !gpu_or_skip("template_size_class_asked_of_the_host") {
        return;
    }
    // ×3 in a 320 × 180 frame: 300 × 16/15 × 3 = 960, on the ladder 1.1¹³ → 1036 px wide, class
    // 2048; the listed verdicts stop at 256.
    let fx = Fx::new(3.0);
    let blake3 = blake3::hash(&std::fs::read(&fx.files["g1"]).unwrap())
        .to_hex()
        .to_string();
    // The host's answers: a pass at the class, a kept refusal there, and none it could give
    // (`{}`: the check did not end in its wait).
    for answer in ["pass", "refused", "none"] {
        let mut asked = Vec::new();
        let run = render(&fx.job(&[], 256), &fx.render_params(), |method, params| {
            asked.push((method.to_string(), params.clone()));
            let checked = match answer {
                "refused" => TemplateChecked {
                    fingerprint: "fp-g1".into(),
                    blake3: blake3.clone(),
                    side: 256,
                    refused: Some(TemplateSizeRefusal {
                        side: 2048,
                        reason: "crashed".into(),
                    }),
                },
                "pass" => TemplateChecked {
                    fingerprint: "fp-g1".into(),
                    blake3: blake3.clone(),
                    side: 2048,
                    refused: None,
                },
                _ => return Ok(json!({})),
            };
            Ok(json!({ "checked": checked }))
        });
        // Asked once for the job, whatever its frames.
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].0, "media.templateSizeCheck");
        assert_eq!(
            asked[0].1,
            json!({ "fingerprint": "fp-g1", "blake3": blake3, "side": 2048 })
        );
        if answer == "none" {
            let e = run.error();
            assert_eq!(e.code, "TEMPLATE_UNCHECKED", "{e:?}");
            assert_eq!(
                (&e.details["reason"], &e.details["side"]),
                (&json!("sizeUnchecked"), &json!(2048)),
                "{e:?}"
            );
        } else if answer == "refused" {
            let e = run.error();
            assert_eq!(e.code, "TEMPLATE_INVALID", "{e:?}");
            assert_eq!(
                (&e.details["side"], &e.details["reason"]),
                (&json!(2048), &json!("crashed")),
                "{e:?}"
            );
        } else {
            let r: RenderResult = serde_json::from_value(run.result().clone()).unwrap();
            let warned: Vec<&str> = r
                .report
                .warnings
                .iter()
                .map(|w| w.code.as_str())
                .filter(|c| *c != "LOUDNESS_TARGET_UNREACHABLE")
                .collect();
            assert!(warned.is_empty(), "{:?}", r.report.warnings);
        }
    }
}

/// A caption whose pinned font is not here: the host's plan and the worker's both leave it
/// unmeasured, and the export refuses `CAPTIONS_UNMEASURED` with the block's keys and items (a
/// look skips it, not drawn; before Task 19 an export refused every caption `notYet`).
#[test]
fn captions_unmeasured_refuses_with_keys() {
    if !gpu_or_skip("captions_unmeasured_refuses_with_keys") {
        return;
    }
    let mut fx = Fx::new(0.5);
    let pin: fin_core::FontPin = serde_json::from_value(json!({
        "family": "Inter", "weight": 700, "italic": false, "face": 0,
        "sha256": "0".repeat(64), "size": 879708, "format": "ttf", "scripts": ["Latn"],
        "source": { "type": "catalog", "entry": "inter", "style": "bold", "catalog": "2026.11.1" }
    }))
    .unwrap();
    fx.p.fonts.pins.insert("Inter|700|normal".into(), pin);
    let word = |text: &str, s: i64| fin_core::Word {
        text: text.into(),
        start: Rational::new(s, 2).unwrap(),
        end: Rational::new(s + 1, 2).unwrap(),
    };
    let block = fin_core::CaptionBlock {
        words: vec![word("one", 0), word("two", 1)],
        style: "preset:bold".into(),
        overrides: BTreeMap::new(),
        source: None,
    };
    let mut captions = Track::new("tc", TrackKind::Caption, "TC");
    captions.items = vec![Item::new(
        "cap1",
        Rational::zero(),
        Rational::from_int(1),
        ItemBody::Caption { block },
    )];
    fx.p.timelines[0].tracks.push(captions);
    // The host's plans with a measurer that has no font bytes, as the worker's has none here.
    struct NoBytes;
    impl fin_text::FontBytes for NoBytes {
        fn get(&self, _: &str) -> Option<std::sync::Arc<[u8]>> {
            None
        }
    }
    let m = fin_text::Measurer::new(std::sync::Arc::new(NoBytes));
    let mut p = fx.render_params();
    for s in &mut p.plan_samples {
        s.blake3 = plan_hash(&eval_frame(&fx.p, "tl1", s.at, Some(&m)).unwrap());
    }
    let run = render(&fx.job(&[], 8192), &p, no_calls);
    let e = run.error();
    assert_eq!(e.code, "CAPTIONS_UNMEASURED", "{e:?}");
    let skip = &e.details["items"][0];
    assert_eq!(
        (&skip["item"], &skip["code"]),
        (&json!("cap1"), &json!("CAPTIONS_UNMEASURED")),
        "{e:?}"
    );
    assert_eq!(
        skip["details"]["keys"],
        json!(["Inter|700|normal"]),
        "{e:?}"
    );
}
