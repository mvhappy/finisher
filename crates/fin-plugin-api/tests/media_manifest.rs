//! Pack shader manifests (plan 8H Task 2): `effects`, `transitions`, `generators` and `luts`
//! entries, typed and validated, consumed only where the host announces each kind (none does
//! yet: Tasks 22–25 add the ids with their consumers).

use std::cell::RefCell;

use fin_core::params::lookup::PinnedRole;
use fin_core::params::{ParamType, Scope};
use fin_plugin_api::manifest::media::PackParam;
use fin_plugin_api::{
    ContentChecks, ContributionKind, FeatureId, Invalid, Manifest, SourceClass, StructuralChecks,
    ValidateCtx,
};
use serde_json::{Value, json};

use crate::support::{MemFiles, check_with, ctx_with, reasons, set};

pub const EFFECT_WGSL: &str = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    return textureLoad(input, vec2i(p.xy), 0) * stage.params[0].x;\n}\n";
pub const TRANSITION_WGSL: &str = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    let at = vec2i(p.xy);\n    return mix(textureLoad(side_a, at, 0), textureLoad(side_b, at, 0), stage.header.progress);\n}\n";
pub const GENERATOR_WGSL: &str = "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    return fin_premultiply(stage.params[0]);\n}\n";
pub const CUBE: &str =
    "TITLE \"warm\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";

/// The media kinds as feature ids, so a test host consumes them (none is announced yet).
pub const MEDIA_KINDS: [&str; 4] = [
    "kind:effects",
    "kind:transitions",
    "kind:generators",
    "kind:luts",
];

/// A content pack with one effect, one transition, one generator and one LUT, all valid.
pub fn pack() -> Value {
    json!({
        "manifestVersion": 1,
        "id": "@acme/looks",
        "version": "1.0.0",
        "kind": "content",
        "hostApi": "^1.0",
        "requires": MEDIA_KINDS,
        "license": "MIT",
        "publisher": { "name": "Acme" },
        "contributes": {
            "effects": [{
                "kind": "glow",
                "wgsl": "shaders/glow.wgsl",
                "stageAbi": 1,
                "params": [
                    { "name": "amount", "type": "number", "min": 0.0, "max": 2.0, "default": 1.0, "unit": "x" },
                    { "name": "tint", "type": "color", "default": "#ffffff" },
                    { "name": "mode", "type": "enum", "values": ["soft", "hard"], "default": "soft" },
                    { "name": "offset", "type": "vec2", "min": [-1.0, -1.0], "max": [1.0, 1.0], "default": [0.0, 0.0] },
                    { "name": "on", "type": "bool", "default": true },
                    { "name": "matte", "type": "assetRef", "kinds": ["matte"] }
                ],
                "inputs": [{ "name": "matte" }]
            }],
            "transitions": [{
                "kind": "wipe",
                "wgsl": "shaders/wipe.wgsl",
                "stageAbi": 1
            }],
            "generators": [{
                "kind": "plasma",
                "wgsl": "shaders/plasma.wgsl",
                "stageAbi": 1,
                "params": [{ "name": "colour", "type": "color", "default": "#336699ff" }]
            }],
            "luts": [{ "name": "warm", "file": "luts/warm.cube" }]
        }
    })
}

pub fn files() -> MemFiles {
    MemFiles::default()
        .with("shaders/glow.wgsl", EFFECT_WGSL.as_bytes())
        .with("shaders/wipe.wgsl", TRANSITION_WGSL.as_bytes())
        .with("shaders/plasma.wgsl", GENERATOR_WGSL.as_bytes())
        .with("luts/warm.cube", CUBE.as_bytes())
}

/// A registry context whose host also consumes the media kinds.
pub fn media_ctx(checks: &dyn ContentChecks) -> ValidateCtx<'_> {
    let mut c = ctx_with(SourceClass::Registry, checks);
    c.features
        .extend(MEDIA_KINDS.iter().map(|k| FeatureId::parse(k).unwrap()));
    c
}

pub fn run(v: &Value) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, &files(), &media_ctx(&StructuralChecks))
}

/// `(path, reason)` of each error.
pub fn errors(r: Result<Manifest, Vec<Invalid>>) -> Vec<(String, String)> {
    match r {
        Ok(_) => Vec::new(),
        Err(e) => e
            .iter()
            .map(|i| {
                (
                    i.path().unwrap_or_default().to_string(),
                    i.reason().unwrap_or(&i.code).to_string(),
                )
            })
            .collect(),
    }
}

#[test]
fn the_pack_fixture_is_valid_and_round_trips() {
    let m = run(&pack()).unwrap();
    let again: Manifest = serde_json::from_value(serde_json::to_value(&m).unwrap()).unwrap();
    assert_eq!(again, m);
    assert_eq!(
        serde_json::to_value(&m).unwrap()["contributes"],
        pack()["contributes"]
    );
}

#[test]
fn generators_is_a_kind() {
    assert_eq!(ContributionKind::ALL.len(), 45);
    assert_eq!(ContributionKind::Generators.key(), "generators");
    assert_eq!(
        ContributionKind::from_key("generators"),
        Some(ContributionKind::Generators)
    );
    let m = run(&pack()).unwrap();
    let kinds = m.contributes.kinds();
    for k in [
        ContributionKind::Effects,
        ContributionKind::Transitions,
        ContributionKind::Generators,
        ContributionKind::Luts,
    ] {
        assert!(kinds.contains(&k), "{k:?}");
    }
    assert!(m.contributes.unsupported().is_empty());
    // Present even when empty, as `hooks`: an unconsuming host refuses it by presence.
    let empty = set(pack(), "/contributes/generators", json!([]));
    let m = run(&empty).unwrap();
    assert!(
        m.contributes
            .kinds()
            .contains(&ContributionKind::Generators)
    );
}

#[test]
fn kinds_still_unsupported_until_served() {
    // Regression: no host announces a media kind yet; each is refused with its `kind:` id.
    for key in ["effects", "transitions", "generators", "luts"] {
        let mut v = pack();
        let only = v["contributes"][key].clone();
        v["contributes"] = json!({ key: only });
        let errs = check_with(
            &v,
            &files(),
            &ctx_with(SourceClass::Registry, &StructuralChecks),
        )
        .unwrap_err();
        assert!(
            errs.iter()
                .any(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED"
                    && e.details["kind"] == key
                    && e.details["feature"] == format!("kind:{key}")),
            "{key}: {errs:?}"
        );
    }
}

#[test]
fn bare_kind_minted_strict() {
    for bad in ["Glow", "glow_x", "glow-x", "9glow", "@acme/looks:glow", ""] {
        let v = set(pack(), "/contributes/effects/0/kind", json!(bad));
        assert_eq!(
            errors(run(&v)),
            [("/contributes/effects/0/kind".into(), "kindName".into())],
            "{bad:?}"
        );
    }
    let long = format!("g{}", "a".repeat(64));
    let v = set(pack(), "/contributes/generators/0/kind", json!(long));
    assert_eq!(
        errors(run(&v)),
        [("/contributes/generators/0/kind".into(), "kindName".into())]
    );
    for good in ["glowX2", "g", "softGlow"] {
        let v = set(pack(), "/contributes/transitions/0/kind", json!(good));
        assert!(run(&v).is_ok(), "{good}");
    }
}

#[test]
fn reserved_effect_kind_refused_at_lowest_host() {
    // Every built-in reserved without a feature binds every pack, whatever it requires.
    for kind in ["blur", "lut", "colorAdjust"] {
        let v = set(pack(), "/contributes/effects/0/kind", json!(kind));
        assert_eq!(
            errors(run(&v)),
            [(
                "/contributes/effects/0/kind".into(),
                "reservedEffectKind".into()
            )],
            "{kind}"
        );
    }
    // A reservation is by table: a transition or generator may be called `blur`.
    let v = set(pack(), "/contributes/generators/0/kind", json!("blur"));
    assert!(run(&v).is_ok());
}

#[test]
fn crossfade_reserved_for_packs() {
    for kind in ["crossfade", "dissolve"] {
        let v = set(pack(), "/contributes/transitions/0/kind", json!(kind));
        assert_eq!(
            errors(run(&v)),
            [(
                "/contributes/transitions/0/kind".into(),
                "reservedTransitionKind".into()
            )],
            "{kind}"
        );
    }
}

#[test]
fn duplicate_kind_refused() {
    let mut v = pack();
    let twin = v["contributes"]["effects"][0].clone();
    v["contributes"]["effects"]
        .as_array_mut()
        .unwrap()
        .push(twin);
    assert_eq!(
        errors(run(&v)),
        [("/contributes/effects/1/kind".into(), "duplicateKind".into())]
    );
    // Pinned specs are keyed by the qualified kind alone, so an effect and a transition of one
    // pack may not share a name either.
    let v = set(pack(), "/contributes/transitions/0/kind", json!("glow"));
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/transitions/0/kind".into(),
            "duplicateKind".into()
        )]
    );
}

#[test]
fn params_outside_subset_refused() {
    for ty in ["time", "rational", "size", "text", "matrix"] {
        let v = set(
            pack(),
            "/contributes/effects/0/params/0",
            json!({ "name": "amount", "type": ty, "default": 1 }),
        );
        assert_eq!(
            errors(run(&v)),
            [("/contributes/effects/0/params/0".into(), "paramType".into())],
            "{ty}"
        );
    }
    // `enabled` is the kernel's switch of every effect; names follow fin-core's rule.
    for name in ["enabled", "a.b", "a#b", ""] {
        let v = set(pack(), "/contributes/effects/0/params/4/name", json!(name));
        assert_eq!(
            errors(run(&v)),
            [("/contributes/effects/0/params/4".into(), "paramName".into())],
            "{name:?}"
        );
    }
    // Only an effect's `enabled` is reserved: a transition or generator may declare one.
    let v = set(
        pack(),
        "/contributes/generators/0/params/0",
        json!({ "name": "enabled", "type": "bool", "default": true }),
    );
    assert_eq!(errors(run(&v)), Vec::<(String, String)>::new());
    let v = set(
        pack(),
        "/contributes/effects/0/params/4/name",
        json!("amount"),
    );
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/effects/0/params/4".into(),
            "duplicateParam".into()
        )]
    );
    // A bound that does not fit the type.
    for (at, bad) in [
        ("/contributes/effects/0/params/0/max", json!([1, 1])),
        ("/contributes/effects/0/params/0/min", json!(5)),
        ("/contributes/effects/0/params/2/values", json!([])),
        ("/contributes/effects/0/params/2/values", json!(["a", "a"])),
        ("/contributes/effects/0/params/5/kinds", json!([])),
        ("/contributes/effects/0/params/4/min", json!(0)),
    ] {
        let v = set(pack(), at, bad.clone());
        let errs = errors(run(&v));
        assert_eq!(errs.len(), 1, "{at} {bad}: {errs:?}");
        assert_eq!(errs[0].1, "paramBounds", "{at} {bad}");
    }
}

#[test]
fn default_outside_range_refused() {
    for (param, default) in [
        (0, json!(3)),
        (0, json!(true)),
        (1, json!("red")),
        (1, json!("#FFFFFF")),
        (2, json!("medium")),
        (3, json!([2, 0])),
        (4, json!(1)),
        (5, json!({ "asset": "a1" })),
    ] {
        let at = format!("/contributes/effects/0/params/{param}");
        let v = set(pack(), &format!("{at}/default"), default.clone());
        assert_eq!(
            errors(run(&v)),
            [(at.clone(), "paramDefault".to_string())],
            "{default}"
        );
    }
    // Every type but assetRef needs one.
    let v = crate::support::remove(pack(), "/contributes/effects/0/params/0/default");
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/effects/0/params/0".into(),
            "paramDefault".into()
        )]
    );
}

#[test]
fn transition_pass_not_same_refused() {
    let v = set(
        pack(),
        "/contributes/transitions/0/passes",
        json!([{ "entry": "main", "size": { "level": 1 } }]),
    );
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/transitions/0/passes/0/size".into(),
            "stagePasses".into()
        )]
    );
    let v = set(
        pack(),
        "/contributes/transitions/0/passes",
        json!([{ "entry": "main", "size": "same" }]),
    );
    assert!(run(&v).is_ok());
}

#[test]
fn asset_input_names_asset_param() {
    // Not an assetRef parameter, or no parameter at all.
    for name in ["amount", "nothing"] {
        let v = set(pack(), "/contributes/effects/0/inputs/0/name", json!(name));
        assert_eq!(
            errors(run(&v)),
            [(
                "/contributes/effects/0/inputs/0".into(),
                "assetInput".into()
            )],
            "{name}"
        );
    }
    // Named twice.
    let v = set(
        pack(),
        "/contributes/effects/0/inputs",
        json!([{ "name": "matte" }, { "name": "matte" }]),
    );
    assert_eq!(
        errors(run(&v)),
        [(
            "/contributes/effects/0/inputs/1".into(),
            "assetInput".into()
        )]
    );
    // At most 4.
    let mut v = pack();
    let params = v["contributes"]["effects"][0]["params"]
        .as_array_mut()
        .unwrap();
    for i in 1..5 {
        params.push(json!({ "name": format!("m{i}"), "type": "assetRef", "kinds": ["image"] }));
    }
    let inputs: Vec<Value> = std::iter::once(json!({ "name": "matte" }))
        .chain((1..5).map(|i| json!({ "name": format!("m{i}") })))
        .collect();
    v["contributes"]["effects"][0]["inputs"] = json!(inputs);
    assert_eq!(
        errors(run(&v)),
        [("/contributes/effects/0/inputs".into(), "assetInput".into())]
    );
}

/// Records the bytes `lut_cube` saw and refuses those that do not start with `TITLE`.
#[derive(Default)]
struct CubeRecorder(RefCell<Vec<Vec<u8>>>);

impl ContentChecks for CubeRecorder {
    fn font_catalog(&self, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn caption_style(&self, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
    fn lut_cube(&self, bytes: &[u8]) -> Result<(), String> {
        self.0.borrow_mut().push(bytes.to_vec());
        if bytes.starts_with(b"TITLE") {
            Ok(())
        } else {
            Err("line 1: no TITLE".into())
        }
    }
}

#[test]
fn lut_file_parsed_at_validation() {
    // The injected parser (fin-compositor's `parse_cube` where linked) sees the file's bytes,
    // and its refusal is the entry's.
    let rec = CubeRecorder::default();
    assert!(check_with(&pack(), &files(), &media_ctx(&rec)).is_ok());
    assert_eq!(*rec.0.borrow(), [CUBE.as_bytes().to_vec()]);
    let bad = files().with("luts/warm.cube", b"LUT_3D_SIZE 2\n");
    let errs = check_with(&pack(), &bad, &media_ctx(&rec)).unwrap_err();
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].reason(), Some("lut"));
    assert_eq!(errs[0].path(), Some("/contributes/luts/0/file"));
    assert!(errs[0].message.contains("no TITLE"), "{}", errs[0].message);
    // The structural default: a file that is no 3D cube.
    let junk = files().with("luts/warm.cube", b"hello");
    assert_eq!(
        reasons(check_with(&pack(), &junk, &media_ctx(&StructuralChecks))),
        ["lut"]
    );
    // A missing file is the files rule's.
    let gone = files().without("luts/warm.cube");
    assert_eq!(
        reasons(check_with(&pack(), &gone, &media_ctx(&StructuralChecks))),
        ["fileMissing"]
    );
    // Names: the content-name rule, once per pack.
    let v = set(pack(), "/contributes/luts/0/name", json!("Warm"));
    assert_eq!(
        errors(run(&v)),
        [("/contributes/luts/0/name".into(), "lutName".into())]
    );
    let mut v = pack();
    let twin = v["contributes"]["luts"][0].clone();
    v["contributes"]["luts"].as_array_mut().unwrap().push(twin);
    assert_eq!(
        errors(run(&v)),
        [("/contributes/luts/1/name".into(), "duplicateLut".into())]
    );
}

#[test]
fn shader_files_are_package_files() {
    let gone = files().without("shaders/glow.wgsl");
    let errs = errors(check_with(&pack(), &gone, &media_ctx(&StructuralChecks)));
    assert_eq!(
        errs,
        [("/contributes/effects/0/wgsl".into(), "fileMissing".into())]
    );
    let v = set(pack(), "/contributes/effects/0/stageAbi", json!(2));
    assert_eq!(
        errors(run(&v)),
        [("/contributes/effects/0/stageAbi".into(), "stageAbi".into())]
    );
}

#[test]
fn pack_params_become_owned_specs() {
    let m = run(&pack()).unwrap();
    let effect = &m.contributes.media.effects.as_ref().unwrap()[0];
    let specs: Vec<_> = effect
        .params
        .iter()
        .map(|p: &PackParam| p.to_spec("@acme/looks:glow", PinnedRole::Effect).unwrap())
        .collect();
    assert_eq!(specs[0].path, "@acme/looks:glow.amount");
    assert_eq!(
        specs[0].scope,
        Scope::Effect {
            kind: "@acme/looks:glow".into()
        }
    );
    assert_eq!(specs[0].ty, ParamType::Number { min: 0.0, max: 2.0 });
    assert_eq!(specs[0].unit.as_deref(), Some("x"));
    assert!(specs[0].animatable && specs[1].animatable && specs[3].animatable);
    assert!(!specs[2].animatable && !specs[4].animatable && !specs[5].animatable);
    assert_eq!(
        serde_json::to_value(&specs[5]).unwrap()["default"],
        Value::Null
    );
}
