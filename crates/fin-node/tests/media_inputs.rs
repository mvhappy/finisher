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
                "id": id, "kind": kind, "path": format!("{id}.mp4"), "fingerprint": format!("fp-{id}"),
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
}
