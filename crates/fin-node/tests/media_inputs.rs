//! The pure parts of a media job's inputs (`src/media/inputs.rs`). The crate is a napi `cdylib`
//! with nothing to link natively, so this includes the napi-free module, as `meta.rs` does.
//!
//! Schema 8's stored paths are the cases of a `legacy` location (plan arch-schema9 step 9.1: a
//! `legacy` asset resolves exactly as its schema-8 fixture did): the helpers below hand them over
//! as `AssetLocation::legacy` under the project folder alone. `media_inputs_roots.rs` holds the
//! cases of the other roots.

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/inputs.rs"]
mod inputs;
mod inputs_view;
#[path = "../src/media/locate.rs"]
mod locate;
#[path = "../src/media/materialise.rs"]
mod materialise;
#[path = "../src/media/roots.rs"]
mod roots;

mod tests {

    use super::inputs::*;
    use super::roots::Roots;
    use fin_core::eval::{EffectPlan, FramePlan, GraphicPlan, Layer, PlanValue};
    use fin_core::eval::{PlanCrop, PlanTransform, SourceRef};
    use fin_core::model::BlendMode;
    use fin_core::{AssetLocation, Rational};
    use serde_json::json;
    use std::collections::BTreeMap;
    use std::fs;

    fn layer(asset: Option<&str>) -> Layer {
        Layer {
            item: "i".into(),
            kind: fin_core::eval::ItemKind::Clip,
            track: "t".into(),
            local: Rational::zero(),
            source: asset.map(|a| SourceRef {
                asset: a.into(),
                time: Rational::zero(),
                r#in: None,
                out: None,
            }),
            transform: PlanTransform::default(),
            crop: PlanCrop::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
            fit: fin_core::model::Fit::Contain,
            frame_blend: fin_core::model::FrameBlend::None,
            effects: vec![],
            mask: None,
            masks: vec![],
            transition: None,
            caption: None,
            graphic: None,
            nested: None,
            children: None,
        }
    }

    use super::inputs_view::{Manifest, source_files, view};

    /// [`super::materialise::original_here`] of schema 8's stored path (a `legacy` location),
    /// as `(file, refusal)`.
    fn manifest_original(
        dir: &std::path::Path,
        stored: &str,
        fingerprint: &str,
    ) -> (Option<fin_media::jobs::BoundFile>, Option<String>) {
        let roots = Roots::project_only(dir);
        let loc = AssetLocation::legacy(stored);
        match super::materialise::original_here(&roots, &loc, fingerprint) {
            Ok(f) => (Some(f), None),
            Err(why) => (None, why.map(str::to_owned)),
        }
    }

    /// [`super::inputs::build_manifest`], bound with the project folder alone mapped.
    fn build_manifest(
        p: &fin_core::Project,
        dir: &std::path::Path,
        plans: &[FramePlan],
        font_cache: Option<&std::path::Path>,
    ) -> Manifest {
        let built = super::inputs::build_manifest(p, plans, font_cache.is_some()).unwrap();
        view(&built, &Roots::project_only(dir), font_cache)
    }

    /// [`super::inputs::build_manifest_for`], bound with the project folder alone mapped.
    fn build_manifest_for(
        p: &fin_core::Project,
        dir: &std::path::Path,
        assets: &std::collections::BTreeSet<String>,
        fonts: &std::collections::BTreeSet<String>,
        font_cache: Option<&std::path::Path>,
    ) -> Manifest {
        let built =
            super::inputs::build_manifest_for(p, assets, fonts, font_cache.is_some()).unwrap();
        view(&built, &Roots::project_only(dir), font_cache)
    }

    fn plan(layers: Vec<Layer>) -> FramePlan {
        FramePlan {
            timeline: "tl".into(),
            t: Rational::zero(),
            resolution: fin_core::model::Resolution {
                width: 16,
                height: 9,
            },
            layers,
            text_engine: None,
            mattes: Default::default(),
        }
    }

    #[test]
    fn references_cover_sources_effects_graphics_and_children() {
        let mut lut = layer(Some("a1"));
        lut.effects.push(EffectPlan {
            id: "e".into(),
            kind: "lut".into(),
            params: BTreeMap::from([("lut".to_owned(), PlanValue::Asset { asset: "a2".into() })]),
        });
        let mut graphic = layer(None);
        graphic.graphic = Some(GraphicPlan {
            asset: "a3".into(),
            time: Rational::zero(),
            slots: BTreeMap::from([("img".to_owned(), PlanValue::Asset { asset: "a4".into() })]),
        });
        let mut nested = layer(None);
        nested.children = Some(vec![layer(Some("a5"))]);
        let got = referenced_assets(&[
            plan(vec![lut, graphic]),
            plan(vec![nested, layer(Some("a1"))]),
        ]);
        assert_eq!(
            got.into_iter().collect::<Vec<_>>(),
            ["a1", "a2", "a3", "a4", "a5"]
        );
        assert!(referenced_assets(&[]).is_empty());
    }

    /// A mask list entry's matte asset, and the layers of the track mattes a plan holds (the
    /// frame's and a nested instance's, hidden tracks' included), are referenced (arch D47).
    #[test]
    fn references_cover_mask_list_mattes_and_track_matte_layers() {
        use fin_core::eval::{MaskLayerPlan, MaskSourcePlan, NestedPlan};
        let entry = |source| MaskLayerPlan {
            id: "mk1".into(),
            mode: fin_core::model::MaskMode::Intersect,
            feather: 0.0,
            choke: 0.0,
            invert: false,
            source,
        };
        let mut top = layer(Some("a1"));
        top.masks = vec![entry(MaskSourcePlan::Matte {
            matte: "m1".into(),
            time: Rational::zero(),
        })];
        let mut matte_layer = layer(Some("a2"));
        matte_layer.masks = vec![entry(MaskSourcePlan::Matte {
            matte: "m2".into(),
            time: Rational::zero(),
        })];
        let mut nested = layer(None);
        nested.children = Some(vec![]);
        nested.nested = Some(NestedPlan {
            timeline: "tl2".into(),
            time: Rational::zero(),
            resolution: fin_core::model::Resolution {
                width: 16,
                height: 9,
            },
            mattes: BTreeMap::from([("t9".to_owned(), vec![layer(Some("a3"))])]),
        });
        let mut p = plan(vec![top, nested]);
        p.mattes = BTreeMap::from([("t3".to_owned(), vec![matte_layer])]);
        assert_eq!(
            referenced_assets(&[p]).into_iter().collect::<Vec<_>>(),
            ["a1", "a2", "a3", "m1", "m2"]
        );
    }

    /// A mask's matte is a referenced asset (plan 6D Task 16, Decision 23): in the manifest
    /// with its kind and original (so 7C's `reads` grant its file), through nested layers too;
    /// a free string that names no asset is not listed.
    #[test]
    fn manifest_lists_mask_matte() {
        let mask = |matte: &str| fin_core::eval::MaskPlan {
            matte: matte.into(),
            feather: 0.0,
            choke: 0.0,
            invert: false,
            time: Rational::zero(),
        };
        let mut top = layer(Some("a1"));
        top.mask = Some(mask("m1"));
        let mut child = layer(Some("a1"));
        child.mask = Some(mask("m2"));
        let mut nested = layer(None);
        nested.children = Some(vec![child]);
        let mut free = layer(Some("a1"));
        free.mask = Some(mask("not-an-asset"));
        let plans = [plan(vec![top, nested, free])];
        assert_eq!(
            referenced_assets(&plans).into_iter().collect::<Vec<_>>(),
            ["a1", "m1", "m2", "not-an-asset"]
        );
        let dir = tempfile::tempdir().unwrap();
        for f in ["a1.mp4", "m1.mp4", "m2.mp4"] {
            fs::write(dir.path().join(f), b"x").unwrap();
        }
        let asset = |id: &str, kind: &str| -> fin_core::Asset {
            serde_json::from_value(json!({
                "id": id, "kind": kind, "location": { "root": { "kind": "legacy" }, "path": format!("{id}.mp4") },
                "fingerprint": format!("fp-{id}"),
                "duration": "1", "video": { "width": 16, "height": 9, "rate": "30" }
            }))
            .unwrap()
        };
        let mut project =
            fin_core::new_project("p1".into(), "P".into(), Rational::from_int(30)).unwrap();
        project.assets.insert("a1".into(), asset("a1", "media"));
        project.assets.insert("m1".into(), asset("m1", "matte"));
        project.assets.insert("m2".into(), asset("m2", "matte"));
        let m = build_manifest(&project, dir.path(), &plans, None);
        let listed: Vec<_> = m
            .assets
            .iter()
            .map(|a| (a.asset.as_str(), a.kind, a.original.is_some()))
            .collect();
        use fin_core::AssetKind::{Matte, Media};
        assert_eq!(
            listed,
            [
                ("a1", Media, true),
                ("m1", Matte, true),
                ("m2", Matte, true)
            ]
        );
    }

    #[test]
    fn writes_are_atomic_and_replace_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        // Its real path: a temp dir under a link (macOS `/tmp`) is refused as a link segment.
        let dir = dunce::canonicalize(tmp.path()).unwrap();
        write_json(dir.as_path(), "x.json", &json!({ "a": 1 })).unwrap();
        assert_eq!(
            fs::read_to_string(dir.as_path().join("x.json")).unwrap(),
            r#"{"a":1}"#
        );
        // A leftover temporary and a changed value.
        fs::write(dir.as_path().join("x.json.tmp"), "junk").unwrap();
        write_json(dir.as_path(), "x.json", &json!({ "a": 2 })).unwrap();
        assert_eq!(
            fs::read_to_string(dir.as_path().join("x.json")).unwrap(),
            r#"{"a":2}"#
        );
        assert!(!dir.as_path().join("x.json.tmp").exists());
        #[cfg(unix)]
        {
            let outside = dir.as_path().join("outside");
            fs::write(&outside, "keep").unwrap();
            fs::remove_file(dir.as_path().join("x.json")).unwrap();
            std::os::unix::fs::symlink(&outside, dir.as_path().join("x.json")).unwrap();
            write_json(dir.as_path(), "x.json", &json!({ "a": 3 })).unwrap();
            assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
            assert_eq!(
                fs::read_to_string(dir.as_path().join("x.json")).unwrap(),
                r#"{"a":3}"#
            );
        }
        let missing = dir.as_path().join("nope");
        assert_eq!(
            write_json(&missing, "x.json", &json!({})).unwrap_err().code,
            "SHM_REFUSED"
        );
    }

    #[test]
    fn originals_are_regular_files_with_the_openers_facts() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(dir.path()).unwrap();
        let file = dir.join("a.mov");
        fs::write(&file, b"12345").unwrap();
        let fp = fin_probe::fingerprint(&file).unwrap();
        let original_file =
            |p: &std::path::Path| manifest_original(&dir, p.to_str().unwrap(), &fp).0;
        let o = original_file(&file).unwrap();
        assert_eq!((o.size, o.path.as_str()), (5, file.to_str().unwrap()));
        assert!(o.mtime_ns.parse::<i64>().unwrap() > 0);
        assert!(original_file(&dir.join("missing.mov")).is_none());
        assert!(original_file(&dir).is_none());
        #[cfg(unix)]
        {
            let link = dir.join("link.mov");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            // An absolute path is resolved: the link's target, with its fingerprint.
            assert_eq!(original_file(&link).unwrap().path, file.to_str().unwrap());
        }
    }

    // ---- font files: only pinned faces whose bytes hash to the pin, inside the project ------

    fn font_asset(id: &str, path: &str, sha256: &str) -> fin_core::Asset {
        fin_core::Asset {
            id: id.into(),
            kind: fin_core::AssetKind::Font,
            location: AssetLocation::legacy(path),
            fingerprint: format!("fp1:{id}"),
            content_hash: None,
            bin: None,
            duration: None,
            video: None,
            audio: None,
            image: None,
            lottie: None,
            font: Some(fin_core::FontFile {
                sha256: sha256.into(),
                size: 4,
                format: fin_core::FontFormat::Ttf,
                faces: Vec::new(),
            }),
            lut: None,
        }
    }

    fn pin(sha256: &str) -> fin_core::FontPin {
        fin_core::FontPin {
            family: "Inter".into(),
            weight: 400,
            italic: false,
            face: 0,
            sha256: sha256.into(),
            size: 4,
            format: fin_core::FontFormat::Ttf,
            scripts: vec!["Latn".into()],
            source: fin_core::FontSource::Catalog {
                entry: "inter".into(),
                style: "400".into(),
                catalog: "2026.11.1".into(),
            },
        }
    }

    /// `p/fonts/good.ttf` (pinned), `p/fonts/other.ttf` (a valid font no pin names), `x.ttf`
    /// beside the project (pinned, its bytes right, its stored path climbing out) and a file
    /// whose bytes are not its pin's (a crafted asset naming a cached face's sha256).
    fn font_project(tmp: &std::path::Path) -> (fin_core::Project, std::path::PathBuf) {
        let dir = tmp.join("p");
        fs::create_dir_all(dir.join("fonts")).unwrap();
        let sha = |b: &[u8]| fin_fonts::sha256_hex(b);
        fs::write(dir.join("fonts/good.ttf"), b"good").unwrap();
        fs::write(dir.join("fonts/other.ttf"), b"othr").unwrap();
        fs::write(tmp.join("x.ttf"), b"outs").unwrap();
        let secret = tmp.join("id_rsa");
        fs::write(&secret, b"PRIVATE KEY").unwrap();
        let mut p =
            fin_core::new_project("p1".into(), "Fonts".into(), Rational::from_int(30)).unwrap();
        let assets = [
            font_asset("f1", "fonts/good.ttf", &sha(b"good")),
            font_asset("f2", "fonts/other.ttf", &sha(b"othr")),
            font_asset("f3", "../x.ttf", &sha(b"outs")),
            font_asset("f4", secret.to_str().unwrap(), &sha(b"cached face")),
        ];
        p.assets = assets.into_iter().map(|a| (a.id.clone(), a)).collect();
        for (k, s) in [
            ("k1", sha(b"good")),
            ("k3", sha(b"outs")),
            ("k4", sha(b"cached face")),
        ] {
            p.fonts.pins.insert(k.into(), pin(&s));
        }
        (p, dir)
    }

    #[test]
    fn look_fonts_are_pinned_inside_and_hash_to_their_pin() {
        let tmp = tempfile::tempdir().unwrap();
        let tmp = dunce::canonicalize(tmp.path()).unwrap();
        let (p, dir) = font_project(&tmp);
        let m = build_manifest(&p, &dir, &[plan(vec![])], None);
        let good = dir.join("fonts").join("good.ttf");
        let files: Vec<(&str, &str)> = m
            .fonts
            .files
            .iter()
            .map(|f| (f.sha256.as_str(), f.original.path.as_str()))
            .collect();
        assert_eq!(
            files,
            [(
                fin_fonts::sha256_hex(b"good").as_str(),
                good.to_str().unwrap()
            )]
        );
        assert_eq!(source_files(&m), [good.to_str().unwrap()]);
    }

    #[test]
    fn look_never_grants_an_original_whose_path_escapes() {
        // `../../outside.mp4` from `<tmp>/a/p` is `<tmp>/outside.mp4`: a file is there, but a
        // stored relative path may not leave the project folder (the originals' rule).
        let tmp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(tmp.path()).unwrap();
        let dir = base.join("a").join("p");
        fs::create_dir_all(&dir).unwrap();
        fs::write(base.join("outside.mp4"), b"not yours").unwrap();
        fs::write(dir.join("in.mp4"), b"mine").unwrap();
        let mut p =
            fin_core::new_project("p1".into(), "Esc".into(), Rational::from_int(30)).unwrap();
        for (id, path) in [("a1", "../../outside.mp4"), ("a2", "in.mp4")] {
            let mut a = font_asset(id, path, "x");
            a.kind = fin_core::AssetKind::Media;
            a.font = None;
            p.assets.insert(id.into(), a);
        }
        let m = build_manifest(
            &p,
            &dir,
            &[plan(vec![layer(Some("a1")), layer(Some("a2"))])],
            None,
        );
        let got: Vec<(&str, bool, Option<&str>)> = m
            .assets
            .iter()
            .map(|a| (a.asset.as_str(), a.original.is_some(), a.refused.as_deref()))
            .collect();
        assert_eq!(got, [("a1", false, Some("escapes")), ("a2", true, None)]);
        assert_eq!(source_files(&m), [dir.join("in.mp4").to_str().unwrap()]);
    }

    // ---- containment: every component walked without following a link (6E Task 7b re-check) --

    fn media_asset(id: &str, path: &str, fingerprint: &str) -> fin_core::Asset {
        let mut a = font_asset(id, path, "x");
        a.kind = fin_core::AssetKind::Media;
        a.font = None;
        a.fingerprint = fingerprint.into();
        a
    }

    fn project_of(assets: Vec<fin_core::Asset>) -> fin_core::Project {
        let mut p =
            fin_core::new_project("p1".into(), "Contain".into(), Rational::from_int(30)).unwrap();
        p.assets = assets.into_iter().map(|a| (a.id.clone(), a)).collect();
        p
    }

    /// `(asset, granted, refused)` of each asset a manifest lists.
    fn verdicts(m: &Manifest) -> Vec<(String, bool, Option<String>)> {
        m.assets
            .iter()
            .map(|a| (a.asset.clone(), a.original.is_some(), a.refused.clone()))
            .collect()
    }

    fn look(p: &fin_core::Project, dir: &std::path::Path) -> Manifest {
        let layers = p.assets.keys().map(|id| layer(Some(id))).collect();
        build_manifest(p, dir, &[plan(layers)], None)
    }

    fn render(p: &fin_core::Project, dir: &std::path::Path) -> Manifest {
        let ids = p.assets.keys().cloned().collect();
        let fonts = p
            .assets
            .values()
            .filter_map(|a| Some(a.font.as_ref()?.sha256.clone()));
        build_manifest_for(p, dir, &ids, &fonts.collect(), None)
    }

    /// `<tmp>/p` (the project) and `<tmp>/outside/id_rsa` (a secret beside it).
    fn tree() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let base = dunce::canonicalize(tmp.path()).unwrap();
        let dir = base.join("p");
        fs::create_dir_all(dir.join("assets")).unwrap();
        fs::create_dir_all(base.join("outside")).unwrap();
        let secret = base.join("outside").join("id_rsa");
        fs::write(&secret, b"PRIVATE KEY").unwrap();
        (tmp, dir, secret)
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_folder_inside_the_project_is_granted_by_its_fingerprint() {
        // Footage behind a linked folder is common: a relative path whose walk meets a link is
        // resolved and checked by its content, as an absolute one is (review call).
        let (_tmp, dir, secret) = tree();
        let outside = secret.parent().unwrap();
        std::os::unix::fs::symlink(outside, dir.join("linked")).unwrap();
        std::os::unix::fs::symlink(outside, dir.join("assets").join("deep")).unwrap();
        fs::write(dir.join("assets").join("in.mp4"), b"mine").unwrap();
        let fp = fin_probe::fingerprint(&secret).unwrap();
        let real = secret.to_str().unwrap().to_owned();
        let p = project_of(vec![
            media_asset("a1", "linked/id_rsa", &fp),
            // A crafted project cannot know the fingerprint of a file it has not read.
            media_asset("a2", "assets/deep/id_rsa", "fp1:0000"),
            // No link on the way: the strict walk, no fingerprint needed.
            media_asset("a3", "assets/in.mp4", "fp"),
        ]);
        let want = [
            ("a1".to_owned(), true, None),
            ("a2".to_owned(), false, Some("changed".to_owned())),
            ("a3".to_owned(), true, None),
        ];
        let in_mp4 = dir.join("assets").join("in.mp4");
        // A look and a render build their manifests here.
        for m in [look(&p, &dir), render(&p, &dir)] {
            assert_eq!(verdicts(&m), want);
            assert_eq!(m.assets[0].original.as_ref().unwrap().path, real);
            assert_eq!(
                source_files(&m),
                [real.clone(), in_mp4.to_str().unwrap().to_owned()]
            );
        }
        // A listen and every asset job (thumbs, proxy, pcm, waveform, probeDeep) take each
        // original from `manifest_original`.
        let (original, why) = manifest_original(&dir, "linked/id_rsa", &fp);
        assert_eq!((original.map(|o| o.path), why), (Some(real.clone()), None));
        let (original, why) = manifest_original(&dir, "assets/deep/id_rsa", "fp1:0000");
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("changed"));
        let (original, why) = manifest_original(&dir, "assets/in.mp4", "fp");
        assert_eq!(original.unwrap().path, in_mp4.to_str().unwrap());
        assert_eq!(why, None);
        // `..` above the project folder is refused before anything is resolved.
        let (original, why) = manifest_original(&dir, "linked/../../outside/id_rsa", &fp);
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("escapes"));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_as_the_leaf_is_resolved_and_checked_by_its_fingerprint() {
        let (_tmp, dir, secret) = tree();
        std::os::unix::fs::symlink(&secret, dir.join("assets").join("key.mp4")).unwrap();
        let base = dir.parent().unwrap();
        std::os::unix::fs::symlink(base.join("nowhere"), dir.join("assets").join("gone.mp4"))
            .unwrap();
        let fp = fin_probe::fingerprint(&secret).unwrap();
        let (original, why) = manifest_original(&dir, "assets/key.mp4", &fp);
        assert_eq!(original.unwrap().path, secret.to_str().unwrap());
        assert_eq!(why, None);
        let (original, why) = manifest_original(&dir, "assets/key.mp4", "fp");
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("changed"));
        // A link that leads nowhere stays a link.
        let (original, why) = manifest_original(&dir, "assets/gone.mp4", &fp);
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("link"));
    }

    #[cfg(unix)]
    #[test]
    fn a_font_through_a_symlinked_folder_is_granted_only_by_its_hash() {
        let (_tmp, dir, secret) = tree();
        let outside = secret.parent().unwrap();
        fs::write(outside.join("f.ttf"), b"good").unwrap();
        std::os::unix::fs::symlink(outside, dir.join("linked")).unwrap();
        let sha = fin_fonts::sha256_hex(b"good");
        let mut p = project_of(vec![
            font_asset("f1", "linked/f.ttf", &sha),
            // The secret through the same link, claiming a cached face's hash: never granted.
            font_asset("f2", "linked/id_rsa", &sha),
        ]);
        p.fonts.pins.insert("k1".into(), pin(&sha));
        for m in [look(&p, &dir), render(&p, &dir)] {
            assert_eq!(source_files(&m), [outside.join("f.ttf").to_str().unwrap()]);
        }
    }

    #[test]
    fn an_empty_file_is_never_granted_by_its_fingerprint() {
        // A size-0 file (`/proc`-style) fingerprints its size and mtime alone: refused.
        let (_tmp, dir, secret) = tree();
        let empty = secret.parent().unwrap().join("empty.mp4");
        fs::write(&empty, b"").unwrap();
        let fp = fin_probe::fingerprint(&empty).unwrap();
        let (original, why) = manifest_original(&dir, empty.to_str().unwrap(), &fp);
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("changed"));
        // Inside the project, with no link on the way, nothing is fingerprinted.
        fs::write(dir.join("assets").join("empty.mp4"), b"").unwrap();
        assert!(
            manifest_original(&dir, "assets/empty.mp4", "fp")
                .0
                .is_some()
        );
    }

    /// With the library's test overlay: a folder whose listing is not local is `cloudOnly`,
    /// never looked into, whether the stored path names it or a link resolves to it.
    #[cfg(all(unix, feature = "test-hooks"))]
    #[test]
    fn a_cloud_only_folder_is_cloud_only_also_behind_a_link() {
        let (_tmp, dir, secret) = tree();
        let outside = secret.parent().unwrap();
        fs::create_dir_all(dir.join("cloud")).unwrap();
        fs::write(dir.join("cloud").join("x.mp4"), b"evicted").unwrap();
        fs::create_dir_all(outside.join("cloudy")).unwrap();
        fs::write(outside.join("cloudy").join("x.mp4"), b"evicted").unwrap();
        let logs = tempfile::tempdir().unwrap();
        let spec = |paths: serde_json::Value| {
            json!({ "openLog": logs.path().join("opens.ndjson"), "paths": paths }).to_string()
        };
        let overlay = fin_library::overlay::FILE;
        fs::write(
            dir.join(overlay),
            spec(json!({ "cloud": { "placeholder": "dataless" } })),
        )
        .unwrap();
        fs::write(
            outside.join(overlay),
            spec(json!({ "cloudy": { "placeholder": "dataless" } })),
        )
        .unwrap();
        let (original, why) = manifest_original(&dir, "cloud/x.mp4", "fp");
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("cloudOnly"));
        let base = dir.parent().unwrap();
        std::os::unix::fs::symlink(outside.join("cloudy"), base.join("via")).unwrap();
        let through = base.join("via").join("x.mp4");
        let fp = fin_probe::fingerprint(&outside.join("cloudy").join("x.mp4")).unwrap();
        let (original, why) = manifest_original(&dir, through.to_str().unwrap(), &fp);
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("cloudOnly"));
    }

    #[test]
    fn an_absolute_original_is_granted_only_when_its_fingerprint_matches() {
        let (_tmp, dir, secret) = tree();
        let media = secret.parent().unwrap().join("clip.mp4");
        fs::write(&media, b"a real clip's bytes").unwrap();
        let fp = fin_probe::fingerprint(&media).unwrap();
        let s = |p: &std::path::Path| p.to_str().unwrap().to_owned();
        let p = project_of(vec![
            // A crafted project naming a secret cannot know its fingerprint.
            media_asset("a1", &s(&secret), "fp1:0000"),
            media_asset("a2", &s(&media), &fp),
            // Another file's fingerprint is no match either.
            media_asset("a3", &s(&secret), &fp),
        ]);
        let want = [
            ("a1".to_owned(), false, Some("changed".to_owned())),
            ("a2".to_owned(), true, None),
            ("a3".to_owned(), false, Some("changed".to_owned())),
        ];
        for m in [look(&p, &dir), render(&p, &dir)] {
            assert_eq!(verdicts(&m), want);
            assert_eq!(source_files(&m), [s(&media)]);
        }
        let (original, why) = manifest_original(&dir, &s(&secret), "fp1:0000");
        assert!(original.is_none());
        assert_eq!(why.as_deref(), Some("changed"));
        let (original, why) = manifest_original(&dir, &s(&media), &fp);
        assert_eq!(original.unwrap().path, s(&media));
        assert_eq!(why, None);
        // A missing absolute original is no file, not a refusal.
        let gone = s(&secret.with_file_name("gone.mp4"));
        assert_eq!(manifest_original(&dir, &gone, &fp), (None, None));
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_path_through_host_links_is_granted_by_its_fingerprint() {
        // macOS `/var` → `/private/var`, a symlinked home or volume: an absolute original is
        // resolved, and its content (the fingerprint through the handle) is the check.
        let (_tmp, dir, secret) = tree();
        let base = dir.parent().unwrap();
        std::os::unix::fs::symlink(secret.parent().unwrap(), base.join("via")).unwrap();
        std::os::unix::fs::symlink(&secret, base.join("leaf.mp4")).unwrap();
        let fp = fin_probe::fingerprint(&secret).unwrap();
        let real = secret.to_str().unwrap();
        let s = |p: std::path::PathBuf| p.to_str().unwrap().to_owned();
        for through in [
            s(base.join("via").join("id_rsa")),
            s(base.join("leaf.mp4")),
            s(dir.join("..").join("outside").join("id_rsa")),
        ] {
            let (original, why) = manifest_original(&dir, &through, &fp);
            assert_eq!(original.map(|o| o.path).as_deref(), Some(real), "{through}");
            assert_eq!(why, None, "{through}");
            // Without the file's own fingerprint it is never granted, however it is reached.
            let (original, why) = manifest_original(&dir, &through, "fp1:0000");
            assert!(original.is_none(), "{through}");
            assert_eq!(why.as_deref(), Some("changed"), "{through}");
        }
        let p = project_of(vec![media_asset(
            "a1",
            &s(base.join("via").join("id_rsa")),
            &fp,
        )]);
        for m in [look(&p, &dir), render(&p, &dir)] {
            assert_eq!(source_files(&m), [real]);
        }
        // A link that leads nowhere is no file.
        std::os::unix::fs::symlink(base.join("nowhere"), base.join("dangling.mp4")).unwrap();
        let (original, _) = manifest_original(&dir, &s(base.join("dangling.mp4")), &fp);
        assert!(original.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn an_absolute_font_through_a_host_link_is_granted_by_its_hash() {
        let (_tmp, dir, secret) = tree();
        let base = dir.parent().unwrap();
        let face = secret.parent().unwrap().join("face.ttf");
        fs::write(&face, b"good").unwrap();
        std::os::unix::fs::symlink(secret.parent().unwrap(), base.join("via")).unwrap();
        let sha = fin_fonts::sha256_hex(b"good");
        let through = base.join("via").join("face.ttf");
        let mut p = project_of(vec![
            font_asset("f1", through.to_str().unwrap(), &sha),
            // The secret through the same link, claiming a cached face's hash: never granted.
            font_asset(
                "f2",
                base.join("via").join("id_rsa").to_str().unwrap(),
                &sha,
            ),
        ]);
        p.fonts.pins.insert("k1".into(), pin(&sha));
        for m in [look(&p, &dir), render(&p, &dir)] {
            assert_eq!(source_files(&m), [face.to_str().unwrap()]);
        }
    }

    #[test]
    fn an_absolute_font_with_its_hash_is_granted() {
        let (_tmp, dir, secret) = tree();
        let face = secret.parent().unwrap().join("face.ttf");
        fs::write(&face, b"good").unwrap();
        let sha = fin_fonts::sha256_hex(b"good");
        let mut p = project_of(vec![font_asset("f1", face.to_str().unwrap(), &sha)]);
        p.fonts.pins.insert("k1".into(), pin(&sha));
        for m in [look(&p, &dir), render(&p, &dir)] {
            assert_eq!(source_files(&m), [face.to_str().unwrap()]);
        }
    }

    #[test]
    fn a_relative_path_climbing_out_is_still_refused() {
        let (_tmp, dir, _secret) = tree();
        fs::write(dir.join("assets").join("in.mp4"), b"mine").unwrap();
        for stored in [
            "../outside/id_rsa",
            "assets/../../outside/id_rsa",
            "assets/../..",
        ] {
            let (original, why) = manifest_original(&dir, stored, "fp");
            assert!(original.is_none(), "{stored}");
            assert_eq!(why.as_deref(), Some("escapes"), "{stored}");
        }
        // `..` that stays inside is followed lexically, never through the folder it names.
        let (original, why) = manifest_original(&dir, "assets/../assets/in.mp4", "fp");
        let in_mp4 = dir.join("assets").join("in.mp4");
        assert_eq!(original.unwrap().path, in_mp4.to_str().unwrap());
        assert_eq!(why, None);
    }
}
