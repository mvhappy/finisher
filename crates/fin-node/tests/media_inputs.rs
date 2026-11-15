//! The pure parts of a media job's inputs (`src/media/inputs.rs`). The crate is a napi `cdylib`
//! with nothing to link natively, so this includes the napi-free module, as `meta.rs` does.

#![allow(dead_code)]
// Tests build and inspect temporary trees by path; none is a library reader.
#![allow(clippy::disallowed_methods)]

#[path = "../src/media/inputs.rs"]
mod inputs;

mod tests {

    use super::inputs::*;
    use fin_core::Rational;
    use fin_core::eval::{EffectPlan, FramePlan, GraphicPlan, Layer, PlanValue};
    use fin_core::eval::{PlanCrop, PlanTransform, SourceRef};
    use fin_core::model::BlendMode;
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
            }),
            transform: PlanTransform::default(),
            crop: PlanCrop::default(),
            opacity: 1.0,
            blend: BlendMode::Normal,
            fit: fin_core::model::Fit::Contain,
            frame_blend: fin_core::model::FrameBlend::None,
            effects: vec![],
            mask: None,
            transition: None,
            caption: None,
            graphic: None,
            nested: None,
            children: None,
        }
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

    #[test]
    fn writes_are_atomic_and_replace_a_link() {
        let dir = tempfile::tempdir().unwrap();
        write_json(dir.path(), "x.json", &json!({ "a": 1 })).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("x.json")).unwrap(),
            r#"{"a":1}"#
        );
        // A leftover temporary and a changed value.
        fs::write(dir.path().join("x.json.tmp"), "junk").unwrap();
        write_json(dir.path(), "x.json", &json!({ "a": 2 })).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("x.json")).unwrap(),
            r#"{"a":2}"#
        );
        assert!(!dir.path().join("x.json.tmp").exists());
        #[cfg(unix)]
        {
            let outside = dir.path().join("outside");
            fs::write(&outside, "keep").unwrap();
            fs::remove_file(dir.path().join("x.json")).unwrap();
            std::os::unix::fs::symlink(&outside, dir.path().join("x.json")).unwrap();
            write_json(dir.path(), "x.json", &json!({ "a": 3 })).unwrap();
            assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
            assert_eq!(
                fs::read_to_string(dir.path().join("x.json")).unwrap(),
                r#"{"a":3}"#
            );
        }
        let missing = dir.path().join("nope");
        assert_eq!(
            write_json(&missing, "x.json", &json!({})).unwrap_err().code,
            "SHM_REFUSED"
        );
    }

    #[test]
    fn originals_are_regular_files_with_the_openers_facts() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.mov");
        fs::write(&file, b"12345").unwrap();
        let o = original_file(&file).unwrap();
        assert_eq!((o.size, o.path.as_str()), (5, file.to_str().unwrap()));
        assert!(o.mtime_ns.parse::<i64>().unwrap() > 0);
        assert!(original_file(&dir.path().join("missing.mov")).is_none());
        assert!(original_file(dir.path()).is_none());
        #[cfg(unix)]
        {
            let link = dir.path().join("link.mov");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            assert!(original_file(&link).is_none());
        }
    }

    // ---- font files: only pinned faces whose bytes hash to the pin, inside the project ------

    fn font_asset(id: &str, path: &str, sha256: &str) -> fin_core::Asset {
        fin_core::Asset {
            id: id.into(),
            kind: fin_core::AssetKind::Font,
            path: path.into(),
            fingerprint: format!("fp1:{id}"),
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
        let tmp = fs::canonicalize(tmp.path()).unwrap();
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
        let base = fs::canonicalize(tmp.path()).unwrap();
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
}
