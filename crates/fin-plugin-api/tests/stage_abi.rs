//! Stage ABI 1's fixed part (arch D48, #315; plugins spec §10.4): the effect header's bytes, the
//! seed function and the reserved bare transition kinds. The WGSL prelude and its `naga`
//! layout test are 8H's; this pins the Rust side they will be checked against.

use fin_core::{
    AssetAdd, Effect, EffectAdd, InsertMode, ItemBody, ItemInsert, ItemSplit, MemIds, Op, Project,
    Rational, SCHEMA_VERSION, TransitionKind, Tx, VideoInfo, apply_tx, new_project,
};
use fin_plugin_api::effect_kinds::{RESERVED_TRANSITION_KINDS, transition_reserved_by};
use fin_plugin_api::stage_abi::{self, Header, offset};
use fin_plugin_api::{FeatureId, host_features};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn header_bytes() {
    assert_eq!(stage_abi::STAGE_ABI, 1);
    assert_eq!(stage_abi::HEADER_BYTES, 64);
    assert_eq!(stage_abi::PARAMS_OFFSET, 64);
    assert_eq!(
        [
            offset::OUT_SIZE,
            offset::IN_SIZE,
            offset::AXIS_SCALE,
            offset::ITEM_TIME,
            offset::FRAME,
            offset::SEED,
        ],
        [0, 8, 16, 24, 28, 32]
    );
    let h = Header {
        out_size: [1920.0, 1080.0],
        in_size: [960.0, 540.0],
        axis_scale: [0.5, 0.5],
        item_time: 1.5,
        frame: 45,
        seed: 0xdead_beef,
    };
    let bytes = stage_abi::encode_header(&h);
    assert_eq!(bytes.len(), 64);
    // Little-endian `f32` pairs at 0, 8, 16; `f32` at 24; `u32` at 28 and 32; 36…63 zero.
    assert_eq!(
        hex(&bytes),
        concat!(
            "0000f04400008744",
            "0000704400000744",
            "0000003f0000003f",
            "0000c03f",
            "2d000000",
            "efbeadde",
            "00000000000000000000000000000000000000000000000000000000",
        )
    );
}

#[test]
fn seed_vectors() {
    // The first 4 little-endian bytes of BLAKE3("fin.stage.seed.v1\0" ‖ id).
    let independent = |id: &str| {
        let mut h = blake3::Hasher::new();
        h.update(b"fin.stage.seed.v1\0");
        h.update(id.as_bytes());
        u32::from_le_bytes(h.finalize().as_bytes()[..4].try_into().unwrap())
    };
    for id in ["fx1", "fx12", "tr3"] {
        assert_eq!(stage_abi::seed(id), independent(id), "{id}");
    }
    assert_eq!(stage_abi::seed("fx1"), SEED_FX1);
    assert_eq!(stage_abi::seed("fx12"), SEED_FX12);
    assert_eq!(stage_abi::seed("tr3"), SEED_TR3);
    assert_ne!(stage_abi::seed("fx1"), stage_abi::seed("fx10"));
}

// Committed vectors of stage ABI 1. Any change to the seed function or its inputs is
// `stageAbi: 2`, and the domain string's version (`fin.stage.seed.v1`) follows `STAGE_ABI`.

/// `seed("fx1")`, stage ABI 1.
const SEED_FX1: u32 = 0xd661_12d0;
/// `seed("fx12")`, stage ABI 1.
const SEED_FX12: u32 = 0xcaba_6405;
/// `seed("tr3")` (a transition id), stage ABI 1.
const SEED_TR3: u32 = 0xcf04_c8fc;

fn tx(ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: "tx-test".into(),
        author: "test".into(),
        branch: "main".into(),
        base_rev: 0,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        ops,
    }
}

fn apply(p: &Project, ops: Vec<Op>) -> fin_core::Applied {
    apply_tx(p, &tx(ops), &mut MemIds::after(p)).unwrap()
}

#[test]
fn split_halves_share_a_seed() {
    let p = new_project("p1".into(), "Demo".into(), Rational::from_int(30)).unwrap();
    let asset: Op = AssetAdd::media(
        "$a",
        "/media/a.mov".to_owned(),
        Rational::from_int(10),
        Some(VideoInfo {
            width: 1920,
            height: 1080,
            rate: Rational::from_int(30),
            display: None,
            rotation: None,
            pixel_aspect: None,
        }),
        None,
        "fp",
    )
    .into();
    let insert: Op = ItemInsert {
        id: "$c".into(),
        track: "t1".into(),
        at: Rational::zero(),
        duration: Rational::from_int(4),
        mode: InsertMode::Ripple,
        body: ItemBody::Clip {
            asset: "$a".into(),
            source_in: Rational::zero(),
            speed: Rational::from_int(1),
        },
    }
    .into();
    let ops = vec![asset, insert];
    let a = apply(&p, ops);
    let clip = a.bindings["$c"].clone();
    let b = apply(
        &a.project,
        vec![
            EffectAdd {
                item: clip.clone(),
                id: "$fx".into(),
                kind: "blur".into(),
                at: None,
                params: Default::default(),
            }
            .into(),
        ],
    );
    let c = apply(
        &b.project,
        vec![
            ItemSplit {
                item: clip,
                offset: Rational::from_int(2),
                id: "$r".into(),
            }
            .into(),
        ],
    );
    let items = &c.project.timelines[0].tracks[0].items;
    assert_eq!(items.len(), 2);
    assert_ne!(items[0].id, items[1].id);
    let effects: Vec<&Effect> = items.iter().map(|i| &i.common.effects[0]).collect();
    assert_eq!(effects[0].id, effects[1].id);
    assert_eq!(
        stage_abi::seed(&effects[0].id),
        stage_abi::seed(&effects[1].id)
    );
}

/// Every built-in transition kind, by an exhaustive match: a new variant fails to compile here
/// until it is listed (and so reserved).
fn builtin_transition_kinds() -> Vec<String> {
    let all = [TransitionKind::Crossfade, TransitionKind::Dissolve];
    for k in all {
        match k {
            TransitionKind::Crossfade | TransitionKind::Dissolve => {}
        }
    }
    all.iter()
        .map(|k| {
            serde_json::to_value(k)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

fn ids(list: &[&str]) -> Vec<FeatureId> {
    list.iter().map(|s| FeatureId::parse(s).unwrap()).collect()
}

#[test]
fn transition_kinds_are_reserved() {
    let builtins = builtin_transition_kinds();
    assert_eq!(builtins, ["crossfade", "dissolve"]);
    for kind in &builtins {
        assert!(
            RESERVED_TRANSITION_KINDS.iter().any(|(_, k)| k == kind),
            "built-in transition kind {kind} has no RESERVED_TRANSITION_KINDS row"
        );
        assert!(transition_reserved_by(&[], kind), "{kind}");
        assert!(
            transition_reserved_by(&ids(&["kind:commands"]), kind),
            "{kind}"
        );
    }
    assert_eq!(RESERVED_TRANSITION_KINDS.len(), builtins.len());
    // A feature-bound row binds only a pack that requires its feature, as the effect table's.
    for (f, k) in RESERVED_TRANSITION_KINDS {
        match f {
            None => assert!(transition_reserved_by(&[], k), "{k}"),
            Some(f) => {
                assert!(host_features().contains(&ids(&[f])[0]), "{k}: {f}");
                assert!(!transition_reserved_by(&[], k), "{k}");
                assert!(transition_reserved_by(&ids(&[f]), k), "{k}");
            }
        }
    }
    assert!(!transition_reserved_by(&[], "wipe"));
    // The two tables are separate: `blur` is an effect kind, not a transition kind.
    assert!(!transition_reserved_by(&[], "blur"));
    assert!(!fin_plugin_api::effect_kinds::reserved_by(&[], "crossfade"));
}
