//! Graphic (Lottie template) layers in `media.look` (6D Task 23): the worker reads the
//! dotLottie's animation with fin-probe's bounded reader, applies the plan's slots, renders
//! the frame at the ladder size with thorvg and hands it to the compositor; the GPU composite
//! is within T1 of the CPU reference over the same thorvg raster (the raster itself is not
//! T0-pinned: thorvg is C++, Decision 25). A template naming a family the project does not pin
//! is the layer's `FONT_UNPINNED` skip. A template is loaded only with a passing check of the
//! bytes read (`in/template-checks.json`; landing review of b8cbee63, S1): otherwise the layer is
//! skipped `TEMPLATE_UNCHECKED`, and the warm worker's caches are keyed by the checked BLAKE3.
// Tests build fixtures and read outputs by path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use crate::media_support;
use crate::support;

use std::collections::BTreeMap;
use std::time::Instant;

use fin_compositor::{LayerIssue, Picture, PictureProvider, RgbaColour, RgbaPicture, compare};
use fin_core::eval::{FramePlan, Layer, PlanValue, eval_frame};
use fin_core::{
    AssetAdd, AssetKind, ImageInfo, InsertMode, ItemBody, ItemInsert, LottieInfo, MemIds, Op,
    ParamValue, Project, Rational, Resolution, SCHEMA_VERSION, SlotSpec, Tx, apply_internal,
    new_project,
};
use fin_graphics::lottie::{self, SlotValue, Template};
use fin_jobs::HostMsg;
use fin_media::Size;
use fin_media::jobs::{
    InputName, JobSnapshot, LookParams, LookResult, MANIFEST_VERSION, ManifestAsset, ManifestFonts,
    PlanSample, RenderManifest, TEMPLATE_CHECKS_FILE, TEMPLATE_CHECKS_VERSION, TemplateChecked,
    TemplateChecks,
};
use media_support::{OUT, gpu_or_skip, plan_hash, read_png, worker_env};
use serde_json::{Value, json};
use support::{Job, Proc, binding, bound_file, no_calls, spawn_with, write_manifest};

/// A 100 × 100 square centred on `(cx, cy)` in `colour`; `fill` is spliced into its colour.
fn square(cx: u32, cy: u32, colour: &str, fill: &str) -> Value {
    let text = format!(
        r#"{{"ty":4,"ip":0,"op":30,"st":0,"sr":1,
          "ks":{{"o":{{"a":0,"k":100}},"r":{{"a":0,"k":0}},"p":{{"a":0,"k":[{cx},{cy},0]}},
                "a":{{"a":0,"k":[0,0,0]}},"s":{{"a":0,"k":[100,100,100]}}}},
          "shapes":[{{"ty":"gr","it":[
            {{"ty":"rc","d":1,"p":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},"r":{{"a":0,"k":20}}}},
            {{"ty":"fl","c":{{"a":0,"k":{colour}{fill}}},"o":{{"a":0,"k":100}},"r":1}},
            {{"ty":"tr","p":{{"a":0,"k":[0,0]}},"a":{{"a":0,"k":[0,0]}},"s":{{"a":0,"k":[100,100]}},
              "r":{{"a":0,"k":0}},"o":{{"a":0,"k":100}}}}]}}]}}"#
    );
    serde_json::from_str(&text).unwrap()
}

/// A 300 × 100, 30 fps, 30-frame template: a red square on the left whose colour is the slot
/// `fill`, a blue one on the right; `fonts` names those families.
fn template(fonts: &[&str]) -> Value {
    let list: Vec<Value> = fonts
        .iter()
        .map(|f| json!({ "fName": format!("{f}-Regular"), "fFamily": f, "fStyle": "Regular" }))
        .collect();
    json!({
        "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 300, "h": 100, "assets": [],
        "fonts": { "list": list },
        "slots": { "fill": { "p": { "a": 0, "k": [1, 0, 0] } } },
        "layers": [
            square(60, 50, "[1,0,0,1]", r#","sid":"fill""#),
            square(230, 50, "[0,0,1,1]", ""),
        ],
    })
}

struct Graphic {
    dir: tempfile::TempDir,
    project: Project,
    asset: String,
    animation: Value,
}

impl Graphic {
    fn new(animation: Value) -> Graphic {
        let fill = ("fill".to_string(), ParamValue::Text("#00ff00".into()));
        Graphic::with(animation, &[("fill", "color")], BTreeMap::from([fill]))
    }

    /// A template declaring `slots` (id, kind), used by an item overriding `overrides`.
    fn with(
        animation: Value,
        slots: &[(&str, &str)],
        overrides: BTreeMap<String, ParamValue>,
    ) -> Graphic {
        Graphic::with_ops(animation, slots, overrides, Vec::new())
    }

    /// [`Graphic::with`], `extra` applied first (assets the overrides name).
    fn with_ops(
        animation: Value,
        slots: &[(&str, &str)],
        overrides: BTreeMap<String, ParamValue>,
        extra: Vec<Op>,
    ) -> Graphic {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("title.lottie");
        fin_probe::fixtures::write_dotlottie(&path, &animation, true);
        let mut ops: Vec<Op> = extra;
        ops.extend::<Vec<Op>>(vec![
            AssetAdd {
                id: "$g".into(),
                kind: AssetKind::LottieTemplate,
                location: fin_core::AssetLocation::legacy(path.to_str().unwrap()),
                fingerprint: "fp-lottie".into(),
                content_hash: None,
                duration: Some(Rational::from_int(1)),
                video: None,
                audio: None,
                image: None,
                lottie: Some(LottieInfo {
                    width: 300,
                    height: 100,
                    rate: Rational::from_int(30),
                    duration: Rational::from_int(1),
                    slots: slots
                        .iter()
                        .map(|(id, kind)| SlotSpec {
                            id: (*id).into(),
                            kind: (*kind).into(),
                        })
                        .collect(),
                    fonts: Vec::new(),
                }),
                font: None,
                lut: None,
                bin: None,
            }
            .into(),
            ItemInsert {
                id: "$i".into(),
                track: "t1".into(),
                at: Rational::zero(),
                duration: Rational::from_int(1),
                mode: InsertMode::Ripple,
                body: ItemBody::Graphic {
                    asset: "$g".into(),
                    slots: overrides,
                    source_in: Rational::zero(),
                },
            }
            .into(),
        ]);
        let mut p = new_project("p1".into(), "Lottie".into(), Rational::from_int(30)).unwrap();
        p.timelines[0].resolution = Resolution {
            width: 1920,
            height: 1080,
        };
        let tx = Tx {
            tx_id: "tx-lottie".into(),
            author: "test".into(),
            branch: "main".into(),
            base_rev: 0,
            schema_version: SCHEMA_VERSION,
            args_hash: None,
            via: None,
            seen_rev: None,
            stack: None,
            subject: None,
            ops,
        };
        let project = apply_internal(&p, &tx, &mut MemIds::after(&p))
            .unwrap()
            .project;
        let asset = project
            .assets
            .values()
            .find(|a| a.kind == AssetKind::LottieTemplate)
            .unwrap()
            .id
            .clone();
        Graphic {
            dir,
            project,
            asset,
            animation,
        }
    }

    fn path(&self) -> std::path::PathBuf {
        self.dir.path().join("title.lottie")
    }

    fn plan(&self, at: Rational) -> FramePlan {
        eval_frame(&self.project, "tl1", at, None).unwrap()
    }

    fn job(&self) -> Job {
        let job = Job::new();
        let snapshot = JobSnapshot {
            branch: "main".into(),
            rev: 1,
            project: self.project.clone(),
        };
        std::fs::write(
            job.path("in/snapshot.json"),
            serde_json::to_vec(&snapshot).unwrap(),
        )
        .unwrap();
        let manifest = RenderManifest {
            version: MANIFEST_VERSION,
            assets: vec![ManifestAsset {
                asset: self.asset.clone(),
                kind: AssetKind::LottieTemplate,
                fingerprint: "fp-lottie".into(),
                input: InputName::asset(&self.asset).unwrap(),
                proxies: Vec::new(),
            }],
            fonts: ManifestFonts::default(),
            pcm: Default::default(),
        };
        let b = binding([(
            InputName::asset(&self.asset).unwrap(),
            bound_file(&self.path()),
        )]);
        write_manifest(&job, &manifest, &b);
        self.checked(&job, Some(&std::fs::read(self.path()).unwrap()));
        job
    }

    /// Writes the job's `in/template-checks.json`: a passing check of `bytes` (the file's, unless
    /// a test names others) for the manifest's fingerprint at every size class, or none.
    fn checked(&self, job: &Job, bytes: Option<&[u8]>) {
        self.checked_at(job, bytes, 8192);
    }

    /// [`Graphic::checked`] with passes up to the class `side` only (#238).
    fn checked_at(&self, job: &Job, bytes: Option<&[u8]>, side: u32) {
        let checks = TemplateChecks {
            version: TEMPLATE_CHECKS_VERSION,
            checks: bytes
                .map(|b| TemplateChecked {
                    fingerprint: "fp-lottie".into(),
                    blake3: blake3::hash(b).to_hex().to_string(),
                    side,
                    refused: None,
                })
                .into_iter()
                .collect(),
        };
        std::fs::write(
            job.path(TEMPLATE_CHECKS_FILE),
            serde_json::to_vec(&checks).unwrap(),
        )
        .unwrap();
    }

    fn params(&self, at: Rational) -> LookParams {
        LookParams {
            timeline: "tl1".into(),
            at: vec![at],
            size: Some(OUT),
            plan_samples: vec![PlanSample {
                at,
                blake3: plan_hash(&self.plan(at)),
            }],
            out_name: "look".into(),
            project_id: None,
            branch: None,
            rev: None,
            out_dir: None,
            originals: false,
        }
    }
}

fn look(job: &Job, params: &LookParams) -> (LookResult, Vec<u8>) {
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    p.hello();
    look_on(&mut p, job, params)
}

/// [`look`] on the warm worker `p` (its caches kept from the jobs before).
fn look_on(p: &mut Proc, job: &Job, params: &LookParams) -> (LookResult, Vec<u8>) {
    let (res, rgba, _) = look_replying(p, job, params, no_calls);
    (res, rgba)
}

/// [`look_on`], the worker's host calls answered by `reply`; also each progress report's phase.
fn look_replying(
    p: &mut Proc,
    job: &Job,
    params: &LookParams,
    reply: impl FnMut(&str, &Value) -> Result<Value, fin_jobs::JobError>,
) -> (LookResult, Vec<u8>, Vec<Option<String>>) {
    let start = job.start(
        "media.look",
        serde_json::to_value(params).unwrap(),
        &[
            "in/snapshot.json",
            "in/manifest.json",
            TEMPLATE_CHECKS_FILE,
            "out/",
        ],
    );
    p.send(&HostMsg::Start(start));
    let run = p.drive(reply);
    let res: LookResult = serde_json::from_value(run.result().clone()).unwrap();
    let (size, rgba) = read_png(&job.out().join(&res.frames[0].file));
    assert_eq!(size, OUT);
    (res, rgba, run.phases.clone())
}

/// The reference's provider: the same thorvg raster the worker must draw.
struct Raster(Vec<u8>, Size);

impl PictureProvider for Raster {
    fn picture(&mut self, _: &Layer) -> Result<Picture<'_>, LayerIssue> {
        Ok(Picture::Rgba(RgbaPicture {
            size: self.1,
            data: &self.0,
            colour: RgbaColour::Rec709Encoded,
            display: Size::new(300, 100),
        }))
    }
}

#[test]
fn look_draws_graphic() {
    if !gpu_or_skip("look_draws_graphic") {
        return;
    }
    let fx = Graphic::new(template(&[]));
    // Half a second in: frame 15 of the template.
    let at = Rational::new(1, 2).unwrap();
    let plan = fx.plan(at);
    let g = plan.layers[0].graphic.as_ref().unwrap();
    assert_eq!(g.slots["fill"], PlanValue::Color([0.0, 1.0, 0.0, 1.0]));
    let job = fx.job();
    let (res, rgba) = look(&job, &fx.params(at));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    // Contain-fitted 300×100 in a 1920×1080 frame is 6.4×; a 640×360 output is a third of
    // that: 2.133…, whose ladder step is 1.1⁸ ≈ 2.144 (644 × 215).
    let size = fin_media::raster::ladder_size(Size::new(300, 100), 6.4 / 3.0, 8192);
    assert_eq!(size, Size::new(644, 215));
    let mut t = Template::load(&serde_json::to_vec(&fx.animation).unwrap()).unwrap();
    let values = BTreeMap::from([("fill".to_string(), SlotValue::Colour([0.0, 1.0, 0.0, 1.0]))]);
    let doc = lottie::slots_json(&values, &["fill".to_string()])
        .unwrap()
        .unwrap();
    t.set_slots(&doc).unwrap();
    let frame = lottie::frame_index(at, Rational::from_int(30), 0, 30) as u32;
    assert_eq!(frame, 15);
    let mut src = Raster(t.render(frame, size).unwrap(), size);
    let reference = fin_compositor::reference::render(&plan, &mut src, OUT).rgba8;
    let t1 = compare::t1(&rgba, &reference);
    assert!(compare::passes(&t1), "T1: {t1:?}");
    // The slot's green is drawn on the left, the template's blue on the right.
    assert_squares(&rgba, 1);
}

/// The template's two squares at the centre row of a look: the left one mostly channel `left`
/// (0 red, 1 green), the right one blue. Their centres (template x 60 and 230 of 300) are at
/// 6.4 / 3 output px a template px about the frame's centre.
fn assert_squares(rgba: &[u8], left: usize) {
    assert_colours(rgba, left, 2);
}

/// [`assert_squares`] with the right square mostly channel `right`.
fn assert_colours(rgba: &[u8], left: usize, right: usize) {
    let at_px = |x: u32, y: u32| {
        let i = ((y * OUT.width + x) * 4) as usize;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    let l = at_px(OUT.width / 2 - 192, OUT.height / 2);
    let r = at_px(OUT.width / 2 + 171, OUT.height / 2);
    let only =
        |px: [u8; 3], k: usize| (0..3).all(|c| if c == k { px[c] > 200 } else { px[c] < 40 });
    assert!(only(l, left), "left {l:?}");
    assert!(only(r, right), "right {r:?}");
}

/// Landing review of b8cbee63, S1: a template is never loaded into thorvg without a passing
/// check of the very bytes read: none listed for its fingerprint is `noVerdict`, a listed check
/// of other bytes (a fingerprint twin, the file changed in place) `otherBytes`; the layer is
/// skipped `TEMPLATE_UNCHECKED` and draws nothing. Only `noVerdict` is retryable (the host starts
/// a check); `otherBytes` is not, since the host keeps listing that pass until the asset's
/// fingerprint changes.
#[test]
fn unchecked_template_not_loaded_at_look() {
    if !gpu_or_skip("unchecked_template_not_loaded_at_look") {
        return;
    }
    let fx = Graphic::new(template(&[]));
    let at = Rational::zero();
    for (bytes, reason, retryable) in [
        (None, "noVerdict", true),
        (Some(&b"other bytes"[..]), "otherBytes", false),
    ] {
        let job = fx.job();
        fx.checked(&job, bytes);
        let (res, rgba) = look(&job, &fx.params(at));
        let skip = serde_json::to_value(&res.skipped).unwrap();
        assert_eq!(skip[0]["code"], "TEMPLATE_UNCHECKED", "{skip}");
        assert_eq!(skip[0]["details"]["reason"], reason, "{skip}");
        assert_eq!(skip[0]["details"]["retryable"], retryable, "{skip}");
        assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]));
    }
}

/// #238: a look drawing the template at 644 × 215 (class 1024) with only the base check's pass
/// listed skips the layer `TEMPLATE_UNCHECKED {reason: sizeUnchecked, side: 1024}`, retryable,
/// and draws nothing; with a pass at 1024 it draws.
#[test]
fn larger_raster_skips_size_unchecked_with_class() {
    if !gpu_or_skip("larger_raster_skips_size_unchecked_with_class") {
        return;
    }
    let fx = Graphic::new(template(&[]));
    let at = Rational::zero();
    let bytes = std::fs::read(fx.path()).unwrap();
    let job = fx.job();
    fx.checked_at(&job, Some(&bytes), 256);
    let (res, rgba) = look(&job, &fx.params(at));
    let skip = serde_json::to_value(&res.skipped).unwrap();
    assert_eq!(skip[0]["code"], "TEMPLATE_UNCHECKED", "{skip}");
    assert_eq!(skip[0]["details"]["reason"], "sizeUnchecked", "{skip}");
    assert_eq!(skip[0]["details"]["side"], 1024, "{skip}");
    assert_eq!(skip[0]["details"]["retryable"], true, "{skip}");
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]));
    let job = fx.job();
    fx.checked_at(&job, Some(&bytes), 1024);
    let (res, _) = look(&job, &fx.params(at));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
}

/// #238: a class with no verdict listed is asked of the host (`media.templateSizeCheck
/// {fingerprint, blake3, side}`), which waits for that class's check: the pass it answers draws
/// the template in this look, asked once for the job's two frames; an answer of other bytes'
/// verdicts is not believed.
#[test]
fn look_waits_for_the_host_size_check() {
    if !gpu_or_skip("look_waits_for_the_host_size_check") {
        return;
    }
    let fx = Graphic::new(template(&[]));
    let bytes = std::fs::read(fx.path()).unwrap();
    let blake3 = blake3::hash(&bytes).to_hex().to_string();
    let mut params = fx.params(Rational::zero());
    params.at.push(Rational::new(1, 2).unwrap());
    params.plan_samples.push(PlanSample {
        at: params.at[1],
        blake3: plan_hash(&fx.plan(params.at[1])),
    });
    for (answer_b3, drawn) in [(blake3.clone(), true), ("0".repeat(64), false)] {
        let job = fx.job();
        fx.checked_at(&job, Some(&bytes), 256);
        let mut asked = Vec::new();
        let mut p = spawn_with(&["media", "--warm"], &worker_env());
        p.hello();
        let (res, _, phases) = look_replying(&mut p, &job, &params, |method, v| {
            asked.push((method.to_owned(), v.clone()));
            Ok(
                json!({ "checked": { "fingerprint": "fp-lottie", "blake3": answer_b3, "side": 1024 } }),
            )
        });
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0].0, "media.templateSizeCheck");
        assert_eq!(
            asked[0].1,
            json!({ "fingerprint": "fp-lottie", "blake3": blake3, "side": 1024 })
        );
        assert_eq!(res.skipped.is_empty(), drawn, "{:?}", res.skipped);
        // A progress report on each side of the wait (the host's stall watch, #238 review F2).
        let waits = phases
            .iter()
            .filter(|p| p.as_deref() == Some("media.templateSizeCheck"));
        assert_eq!(waits.count(), 2, "{phases:?}");
    }
}

/// #238: the class is decided before thorvg loads the template: a template thorvg refuses
/// (`TEMPLATE_INVALID {reason: loadFailed}` once loaded) at a class with no pass is skipped
/// `sizeUnchecked`, never loaded.
#[test]
fn thorvg_not_loaded_before_class_decision() {
    if !gpu_or_skip("thorvg_not_loaded_before_class_decision") {
        return;
    }
    // Frames outside the shim's bounds (op ≤ ip): thorvg's load refuses it.
    let mut t = template(&[]);
    t["op"] = json!(0);
    let fx = Graphic::new(t);
    let bytes = std::fs::read(fx.path()).unwrap();
    for (side, code) in [(1024, "TEMPLATE_INVALID"), (256, "TEMPLATE_UNCHECKED")] {
        let job = fx.job();
        fx.checked_at(&job, Some(&bytes), side);
        let (res, _) = look(&job, &fx.params(Rational::zero()));
        let skip = serde_json::to_value(&res.skipped).unwrap();
        assert_eq!(skip[0]["code"], code, "{side}: {skip}");
    }
}

/// A replay trusts nothing in its directory (review of 6D Task 25, S1; #282): without
/// `--trust-checks` (or `--reference`) the directory's `in/template-checks.json` is not granted,
/// so its template is never loaded (`TEMPLATE_UNCHECKED {reason: noVerdict}`), however the file
/// vouches for it; with `--trust-checks` it is drawn. The SVG's case is `media_svgs.rs`'s, and
/// both files' without a GPU are `replay_reads_check_files_only_when_trusted_without_gpu` there.
#[test]
fn replay_grants_template_checks_only_when_trusted() {
    if !gpu_or_skip("replay_grants_template_checks_only_when_trusted") {
        return;
    }
    let fx = Graphic::new(template(&[]));
    let at = Rational::zero();
    for (flags, drawn) in [(&[][..], false), (&["--trust-checks"][..], true)] {
        let job = fx.job();
        std::fs::write(
            job.path("in/params.json"),
            serde_json::to_vec(&fx.params(at)).unwrap(),
        )
        .unwrap();
        let out = std::process::Command::new(support::BIN)
            .args(["media", "--replay", job.dir.path().to_str().unwrap()])
            .arg("--originals-anywhere")
            .args(flags)
            .env_clear()
            .envs(worker_env())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{flags:?}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
        let res: LookResult = serde_json::from_value(answer["result"].clone()).unwrap();
        if drawn {
            assert!(res.skipped.is_empty(), "{flags:?}: {:?}", res.skipped);
        } else {
            let skip = serde_json::to_value(&res.skipped).unwrap();
            assert_eq!(skip[0]["code"], "TEMPLATE_UNCHECKED", "{skip}");
            assert_eq!(skip[0]["details"]["reason"], "noVerdict", "{skip}");
        }
    }
}

/// Two files under one fingerprint (the manifest's `fp-lottie`) never share the warm worker's
/// template or frame cache: both are keyed by the checked BLAKE3, so the second file's look draws
/// its own bytes (its right square red), not the first's cached frame.
#[test]
fn fingerprint_twins_never_share_a_cache_entry() {
    if !gpu_or_skip("fingerprint_twins_never_share_a_cache_entry") {
        return;
    }
    let fx = Graphic::new(template(&[]));
    let at = Rational::zero();
    let mut p = spawn_with(&["media", "--warm"], &worker_env());
    p.hello();
    let (res, rgba) = look_on(&mut p, &fx.job(), &fx.params(at));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_squares(&rgba, 1);
    let mut twin = template(&[]);
    twin["layers"][1] = square(230, 50, "[1,0,0,1]", "");
    fin_probe::fixtures::write_dotlottie(&fx.path(), &twin, true);
    let (res, rgba) = look_on(&mut p, &fx.job(), &fx.params(at));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_colours(&rgba, 1, 0);
}

/// A slot the template declares but no layer uses: thorvg refuses a slot document naming only
/// such slots, so the look leaves an override of it out (nothing draws through it) and draws
/// the rest: the template's own red with only the unused slot set, the item's green beside it.
#[test]
fn unused_slot_override_left_out_at_look() {
    if !gpu_or_skip("unused_slot_override_left_out_at_look") {
        return;
    }
    let mut anim = template(&[]);
    anim["slots"]["unused"] = json!({ "p": { "a": 0, "k": 40 } });
    let unused = ("unused".to_string(), ParamValue::Number(25.0));
    let green = ("fill".to_string(), ParamValue::Text("#00ff00".into()));
    for (overrides, left) in [
        (BTreeMap::from([unused.clone()]), 0),
        (BTreeMap::from([unused, green]), 1),
    ] {
        let slots = [("fill", "color"), ("unused", "number")];
        let fx = Graphic::with(anim.clone(), &slots, overrides);
        let at = Rational::zero();
        assert!(
            fx.plan(at).layers[0]
                .graphic
                .as_ref()
                .unwrap()
                .slots
                .contains_key("unused")
        );
        let job = fx.job();
        let (res, rgba) = look(&job, &fx.params(at));
        assert!(res.skipped.is_empty(), "{:?}", res.skipped);
        assert_squares(&rgba, left);
    }
}

#[test]
fn unpinned_template_font_skipped_at_look() {
    if !gpu_or_skip("unpinned_template_font_skipped_at_look") {
        return;
    }
    let fx = Graphic::new(template(&["Nope Sans"]));
    let at = Rational::zero();
    let job = fx.job();
    let (res, rgba) = look(&job, &fx.params(at));
    let skip = serde_json::to_value(&res.skipped).unwrap();
    assert_eq!(skip[0]["code"], "FONT_UNPINNED", "{skip}");
    assert_eq!(
        skip[0]["details"]["families"],
        json!(["Nope Sans"]),
        "{skip}"
    );
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]));
}

/// A bound slot thorvg refuses is the layer's refusal, never left out: here a `sid` on a
/// Twist (`tw`) modifier's angle, a property (so `Prepared::bound` counts it) that thorvg
/// 1.1.3 skips unparsed (Twist is unsupported), so it registers no slot and a document of it
/// alone is refused. The look skips the layer with `TEMPLATE_INVALID {reason: slots}` and
/// draws nothing of it.
#[test]
fn refused_bound_slot_fails_the_layer_at_look() {
    if !gpu_or_skip("refused_bound_slot_fails_the_layer_at_look") {
        return;
    }
    let mut anim = template(&[]);
    let twist = json!({ "ty": "tw", "a": { "a": 0, "k": 10, "sid": "ghost" } });
    anim["layers"][0]["shapes"][0]["it"]
        .as_array_mut()
        .unwrap()
        .insert(0, twist);
    anim["slots"]["ghost"] = json!({ "p": { "a": 0, "k": 1 } });
    let bytes = serde_json::to_vec(&anim).unwrap();
    assert!(lottie::prepare(&bytes).unwrap().bound.contains("ghost"));
    let ghost = ("ghost".to_string(), ParamValue::Number(2.0));
    let slots = [("fill", "color"), ("ghost", "number")];
    let fx = Graphic::with(anim, &slots, BTreeMap::from([ghost]));
    let at = Rational::zero();
    let job = fx.job();
    let (res, rgba) = look(&job, &fx.params(at));
    let skip = serde_json::to_value(&res.skipped).unwrap();
    assert_eq!(res.skipped.len(), 1, "{skip}");
    assert_eq!(skip[0]["code"], "TEMPLATE_INVALID", "{skip}");
    assert_eq!(skip[0]["details"]["reason"], "slots", "{skip}");
    assert!(rgba.as_chunks::<4>().0.iter().all(|p| p[..3] == [0, 0, 0]));
}

/// A `sid` on a layer object registers no thorvg slot, so it is not bound: an override of it
/// is left out, alone (the template's red) or beside a bound one (the item's green).
#[test]
fn layer_object_sid_left_out_at_look() {
    if !gpu_or_skip("layer_object_sid_left_out_at_look") {
        return;
    }
    let mut anim = template(&[]);
    anim["layers"][0]["sid"] = json!("ghost");
    anim["slots"]["ghost"] = json!({ "p": { "a": 0, "k": 1 } });
    let bytes = serde_json::to_vec(&anim).unwrap();
    assert!(!lottie::prepare(&bytes).unwrap().bound.contains("ghost"));
    let ghost = ("ghost".to_string(), ParamValue::Number(2.0));
    let green = ("fill".to_string(), ParamValue::Text("#00ff00".into()));
    for (overrides, left) in [
        (BTreeMap::from([ghost.clone()]), 0),
        (BTreeMap::from([ghost, green]), 1),
    ] {
        let slots = [("fill", "color"), ("ghost", "number")];
        let fx = Graphic::with(anim.clone(), &slots, overrides);
        let at = Rational::zero();
        let job = fx.job();
        let (res, rgba) = look(&job, &fx.params(at));
        assert!(res.skipped.is_empty(), "{:?}", res.skipped);
        assert_squares(&rgba, left);
    }
}

/// An image slot nothing binds is never read: its override names an image the job's manifest
/// does not hold (reading it would be `MEDIA_MISSING`), and the look draws with no skip.
#[test]
fn unbound_image_slot_not_read_at_look() {
    if !gpu_or_skip("unbound_image_slot_not_read_at_look") {
        return;
    }
    let mut anim = template(&[]);
    anim["slots"]["logo"] = json!({ "p": { "w": 8, "h": 8, "u": "/i/", "p": "logo.png", "e": 0 } });
    let bytes = serde_json::to_vec(&anim).unwrap();
    let p = lottie::prepare(&bytes).unwrap();
    assert!(p.image_slots.iter().any(|s| s == "logo") && !p.bound.contains("logo"));
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("logo.png");
    std::fs::write(&png, b"not a png").unwrap();
    let image = AssetAdd {
        kind: AssetKind::Image,
        image: Some(ImageInfo {
            width: 8,
            height: 8,
        }),
        duration: None,
        ..AssetAdd::media(
            "$img",
            fin_core::AssetLocation::legacy(png.to_str().unwrap()),
            Rational::from_int(1),
            None,
            None,
            "fp-png",
        )
    };
    let logo = (
        "logo".to_string(),
        ParamValue::Asset {
            asset: "$img".into(),
        },
    );
    let green = ("fill".to_string(), ParamValue::Text("#00ff00".into()));
    let slots = [("fill", "color"), ("logo", "image")];
    let fx = Graphic::with_ops(
        anim,
        &slots,
        BTreeMap::from([logo, green]),
        vec![image.into()],
    );
    let at = Rational::zero();
    let plan = fx.plan(at);
    let g = plan.layers[0].graphic.as_ref().unwrap();
    assert!(
        matches!(g.slots["logo"], PlanValue::Asset { .. }),
        "{:?}",
        g.slots
    );
    let job = fx.job();
    let (res, rgba) = look(&job, &fx.params(at));
    assert!(res.skipped.is_empty(), "{:?}", res.skipped);
    assert_squares(&rgba, 1);
}

/// A 1080p template of 40 rounded squares (half of them in the slot's colour): one frame,
/// rendered by thorvg at 1920 × 1080. At most 5 ms in a release build under
/// `FIN_STRICT_TIMING=1`; otherwise measured and printed.
#[test]
fn budget_frame_1080() {
    let mut layers = Vec::new();
    for i in 0..40u32 {
        let (cx, cy) = (100 + (i % 10) * 190, 150 + (i / 10) * 260);
        let fill = if i % 2 == 0 { r#","sid":"fill""# } else { "" };
        layers.push(square(cx, cy, "[0.9,0.4,0.1,1]", fill));
    }
    let anim = json!({
        "v": "5.7.0", "fr": 30, "ip": 0, "op": 30, "w": 1920, "h": 1080, "assets": [],
        "slots": { "fill": { "p": { "a": 0, "k": [1, 0, 0] } } }, "layers": layers,
    });
    let mut t = Template::load(&serde_json::to_vec(&anim).unwrap()).unwrap();
    t.set_slots(r#"{"fill":{"p":{"a":0,"k":[0,1,0]}}}"#)
        .unwrap();
    let size = Size::new(1920, 1080);
    t.render(0, size).unwrap();
    // Every frame of the template after the warm-up one, twice (58 renders).
    let mut times = Vec::new();
    for f in (1..30).chain(1..30) {
        let start = Instant::now();
        t.render(f, size).unwrap();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    eprintln!(
        "budget_frame_1080: median {median:.2} ms, p95 {p95:.2} ms (min {:.2}, max {:.2}, n {})",
        times[0],
        times[times.len() - 1],
        times.len()
    );
    let strict = std::env::var("FIN_STRICT_TIMING").is_ok_and(|v| v == "1");
    if strict && !cfg!(debug_assertions) {
        assert!(median <= 5.0, "a 1080p frame took {median:.2} ms");
    }
}
