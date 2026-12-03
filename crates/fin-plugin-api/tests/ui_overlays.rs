//! Overlay mappings and mark shapes: `ui.overlays.timeline`, `.preview` and `.clip` (plan 8K
//! Task 3; first-class spec §5.3, §5.13, §6.4).

use crate::support;

use fin_core::analysis::{
    MarkSet, TWord, Transcript, TranscriptModels, WordTiming, marks as project,
};
use fin_plugin_api::manifest::ui::marks::{
    CLIP_AS, CLIP_MARKS_MAX, ClipAs, LANE_MARKS_MAX, MARK_SHAPES, MarkShape, OverlayTarget,
    mark_budget,
};
use fin_plugin_api::manifest::ui::spaces::On;
use fin_plugin_api::manifest::ui::tables;
use serde_json::{Value, json};
use support::set;
use support::ui::{enum_values, only, pack, refused, run};

const KEYS: &[&str] = &["cmd.noop", "ov.words", "ov.faces"];

fn commands() -> Value {
    json!([{ "name": "noop", "title": "cmd.noop", "args": { "type": "object", "additionalProperties": false } }])
}

fn overlays() -> Value {
    json!({
        "timeline": [
            { "id": "words", "artifact": "transcript", "marks": "words", "as": "range", "space": "time", "label": "ov.words" },
            { "id": "faces-lane", "artifact": "@acme/vision:faces", "marks": "boxes", "as": "marker", "space": "track",
              "when": { "path": "artifact.@acme/vision:faces.present" } }
        ],
        "preview": [
            { "id": "faces", "artifact": "@acme/vision:faces", "marks": "boxes", "as": "box", "space": "source", "label": "ov.faces" },
            { "id": "cut-path", "slot": "@other/pack:crop/path", "as": "polyline", "space": "canvas" }
        ],
        "clip": [
            { "id": "pauses", "for": "item:clip", "artifact": "transcript", "marks": "silences", "as": "heat", "space": "itemTime" },
            { "id": "fx-keys", "for": "effect:blur", "artifact": "transcript", "marks": "fillers", "as": "ticks", "space": "itemTime" }
        ]
    })
}

fn with(pointer: &str, value: Value) -> Value {
    pack(
        commands(),
        json!({ "overlays": set(overlays(), pointer, value) }),
    )
}

const AT: &str = "/contributes/ui/overlays";

#[test]
fn overlays_validate() {
    let m = run(&pack(commands(), json!({ "overlays": overlays() })), KEYS).unwrap();
    let o = m.contributes.ui.unwrap().overlays.unwrap();
    assert_eq!(o.timeline.as_ref().unwrap()[0].shape, MarkShape::Range);
    assert_eq!(o.clip.as_ref().unwrap()[0].style, ClipAs::Heat);
    assert_eq!(serde_json::to_value(&o).unwrap(), overlays());
}

#[test]
fn mark_shapes_closed() {
    assert_eq!(
        MARK_SHAPES,
        [
            "marker", "range", "heat", "box", "path", "polyline", "polygon", "label", "thumb"
        ]
    );
    assert_eq!(
        enum_values(schemars::schema_for!(MarkShape).to_value()),
        MARK_SHAPES
    );
    assert_eq!(CLIP_AS, ["strip", "heat", "ticks", "keys", "label"]);
    assert_eq!(
        enum_values(schemars::schema_for!(ClipAs).to_value()),
        CLIP_AS
    );
    let t = serde_json::to_value(tables::export()).unwrap();
    assert_eq!(t["markShapes"], json!(MARK_SHAPES));
    assert_eq!(t["clipAs"], json!(CLIP_AS));
    for shape in ["circle", "html", "image", "Box"] {
        let errs = run(&with("/timeline/0/as", json!(shape)), KEYS).unwrap_err();
        assert_eq!(errs.len(), 1, "{shape}: {errs:?}");
        assert_eq!(errs[0].reason(), Some("schema"), "{shape}");
    }
    // A shape drawn where the overlay is not: a heat strip over the picture, a box over time.
    refused(
        &with("/preview/0/as", json!("heat")),
        KEYS,
        &format!("{AT}/preview/0/as"),
        "shapeTarget",
    );
    refused(
        &with("/timeline/0/as", json!("polygon")),
        KEYS,
        &format!("{AT}/timeline/0/as"),
        "shapeTarget",
    );
    assert!(MarkShape::Label.drawn_on(On::Preview) && MarkShape::Label.drawn_on(On::Timeline));
}

#[test]
fn overlay_mapping_names_known_artifact_and_marks() {
    // An artifact kind that does not parse.
    for kind in ["nope", "Transcript", "@acme:faces", "@acme/vision:Faces"] {
        refused(
            &with("/timeline/0/artifact", json!(kind)),
            KEYS,
            &format!("{AT}/timeline/0/artifact"),
            "artifactUnknown",
        );
    }
    // A built-in kind not produced yet (8D–8F) is reserved.
    let e = refused(
        &with("/timeline/0/artifact", json!("scenes")),
        KEYS,
        &format!("{AT}/timeline/0/artifact"),
        "reserved",
    );
    assert_eq!(e.details["name"], json!("scenes"));
    // A transcript's marks are its mark sets; 8D's names are reserved.
    for set_name in MarkSet::ALL.map(|s| s.as_str()) {
        run(&with("/timeline/0/marks", json!(set_name)), KEYS).unwrap();
    }
    refused(
        &with("/timeline/0/marks", json!("sentences")),
        KEYS,
        &format!("{AT}/timeline/0/marks"),
        "marksUnknown",
    );
    let e = refused(
        &with("/timeline/0/marks", json!("beats")),
        KEYS,
        &format!("{AT}/timeline/0/marks"),
        "reserved",
    );
    assert_eq!(e.details["name"], json!("beats"));
    // A pack kind's mark set is a name until its artifacts declare theirs.
    refused(
        &with("/preview/0/marks", json!("Face Boxes")),
        KEYS,
        &format!("{AT}/preview/0/marks"),
        "marksUnknown",
    );
    // An artifact needs its marks; a source is an artifact or a slot, exactly one, and a slot's
    // pointer selects its marks.
    refused(
        &support::remove(
            with("/timeline/0/label", json!("ov.words")),
            "/contributes/ui/overlays/timeline/0/marks",
        ),
        KEYS,
        &format!("{AT}/timeline/0"),
        "marksUnknown",
    );
    for (pointer, value) in [
        ("/preview/1/artifact", json!("transcript")),
        ("/preview/1/marks", json!("words")),
    ] {
        refused(
            &with(pointer, value),
            KEYS,
            &format!("{AT}/preview/1"),
            "overlaySource",
        );
    }
    refused(
        &support::remove(
            with("/preview/0/label", json!("ov.faces")),
            "/contributes/ui/overlays/preview/0/artifact",
        ),
        KEYS,
        &format!("{AT}/preview/0"),
        "overlaySource",
    );
    refused(
        &with("/preview/1/slot", json!("@other/pack:Crop")),
        KEYS,
        &format!("{AT}/preview/1/slot"),
        "slotPath",
    );
    // The plugin's own slot needs its `slots` (refused as a kind until 8H).
    refused(
        &with("/preview/1/slot", json!("@acme/glue:crop/path")),
        KEYS,
        &format!("{AT}/preview/1/slot"),
        "slotUndeclared",
    );
    // Spaces as handles' and tools': known, and drawn where the overlay is.
    let e = only(&with("/timeline/0/space", json!("frames")), KEYS);
    assert_eq!(e.code, "UI_SPACE_UNKNOWN");
    assert_eq!(e.details["space"], json!("frames"));
    refused(
        &with("/timeline/0/space", json!("canvas")),
        KEYS,
        &format!("{AT}/timeline/0/space"),
        "spaceTarget",
    );
    refused(
        &with("/preview/0/space", json!("time")),
        KEYS,
        &format!("{AT}/preview/0/space"),
        "spaceTarget",
    );
}

#[test]
fn clip_overlay_space_is_item_time() {
    for space in ["time", "item", "track"] {
        refused(
            &with("/clip/0/space", json!(space)),
            KEYS,
            &format!("{AT}/clip/0/space"),
            "spaceTarget",
        );
    }
    let e = only(&with("/clip/0/space", json!("clipTime")), KEYS);
    assert_eq!(e.code, "UI_SPACE_UNKNOWN");
    // A clip overlay is for an item kind or an effect kind.
    for target in [
        "asset",
        "slot:@acme/glue:x",
        "item:nope",
        "effect:nope",
        "clip",
    ] {
        refused(
            &with("/clip/0/for", json!(target)),
            KEYS,
            &format!("{AT}/clip/0/for"),
            "overlayTarget",
        );
    }
    // Ids are surface ids, unique among the plugin's surfaces, every overlay list included.
    refused(
        &with("/clip/1/id", json!("words")),
        KEYS,
        &format!("{AT}/clip/1/id"),
        "duplicateSurface",
    );
}

fn word(i: u64) -> TWord {
    TWord {
        text: format!("w{i}"),
        spoken: None,
        start_ms: i * 100,
        end_ms: i * 100 + 80,
        conf: 0.9,
        timing: WordTiming::Aligned,
        speaker: None,
        filler: false,
    }
}

#[test]
fn clip_marks_capped_apart_from_lane() {
    assert_eq!((CLIP_MARKS_MAX, LANE_MARKS_MAX), (200, 2_000));
    assert_eq!(mark_budget(OverlayTarget::Clip), CLIP_MARKS_MAX);
    assert_eq!(mark_budget(OverlayTarget::Lane), LANE_MARKS_MAX);
    let t = serde_json::to_value(tables::export()).unwrap();
    assert_eq!(
        (t["clipMarksMax"].clone(), t["laneMarksMax"].clone()),
        (json!(200), json!(2000))
    );
    // A lane of 3,000 words; one clip spans 500 of them.
    let tr = Transcript {
        language: "en".into(),
        models: TranscriptModels {
            asr: "a".into(),
            aligner: "b".into(),
            corrector: "c".into(),
        },
        words: (0..3_000).map(word).collect(),
        segments: Vec::new(),
        silences: Vec::new(),
    };
    let (clip_from, clip_to) = (100_000, 150_000);
    let clip = || {
        project(
            &tr,
            MarkSet::Words,
            clip_from,
            clip_to,
            mark_budget(OverlayTarget::Clip),
        )
    };
    let lane = || {
        project(
            &tr,
            MarkSet::Words,
            0,
            300_000,
            mark_budget(OverlayTarget::Lane),
        )
    };
    // Each in either order: neither budget reduces the other.
    for (c, l) in [(clip(), lane()), {
        let l = lane();
        (clip(), l)
    }] {
        // Each is decimated by its own budget alone: the clip's step from 500 and 200, the
        // lane's from 3,000 and 2,000.
        assert_eq!((c.total, c.step), (500, 3));
        assert_eq!((l.total, l.step), (3_000, 2));
        assert!(c.marks.len() <= CLIP_MARKS_MAX as usize && c.marks.len() > 100);
        assert!(l.marks.len() <= LANE_MARKS_MAX as usize && l.marks.len() > 1_000);
        // Alone, the clip's marks are the same: the lane's query took nothing from them.
        assert_eq!(c, clip());
        assert!(
            c.marks
                .iter()
                .all(|m| m.start_ms >= clip_from && m.start_ms < clip_to)
        );
    }
}
