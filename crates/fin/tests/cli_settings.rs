//! `fin param|keyframe|effect|style|schema param|eval` (plan 4C Task 24) against the
//! `FIN_OFFLINE_SNAPSHOT` hook: dry-run documents, values typed by the registry, refusals with
//! their exit codes and fixes, and `eval` needing a server. The captions and fonts commands are
//! in `cli_captions.rs` and `cli_fonts.rs`; live commits of these in `cli_settings_online.rs`.

use crate::support;

use serde_json::{Value, json};
use support::settings::snapshot;
use support::{Run, offline};

fn run(args: &[&str]) -> Run {
    offline(&snapshot(), args)
}

fn dry(args: &[&str]) -> Value {
    let r = run(args);
    assert_eq!(r.code, 0, "{args:?}: {}", r.stdout);
    assert_eq!(r.json["dryRun"], true, "{args:?}");
    r.json
}

fn refused(args: &[&str], exit: i32, code: &str, fix: &str) -> Value {
    let r = run(args);
    assert_eq!(r.code, exit, "{args:?}: {}", r.stdout);
    assert_eq!(r.json["error"]["code"], code, "{args:?}: {}", r.stdout);
    let f = r.json["error"]["fix"].as_str().unwrap_or_default();
    assert!(f.contains(fix), "{args:?}: fix {f:?} lacks {fix:?}");
    r.json["error"].clone()
}

/// The ops a dry run's diff came from are not echoed, so tests read the changes.
fn changes(doc: &Value) -> &Vec<Value> {
    doc["diff"]["changes"].as_array().unwrap()
}

#[test]
fn param_set_types_values_by_the_registry() {
    let doc = dry(&["param", "set", "g1", "opacity", "50%"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "g1", "path": "opacity", "value": 0.5, "unit": null })
    );
    assert_eq!(changes(&doc)[0]["path"], "opacity");
    let doc = dry(&["param", "set", "c1", "transform.rotation", "45deg"]);
    assert_eq!(doc["resolved"]["value"], 45.0);
    assert_eq!(doc["resolved"]["unit"], "deg");
    let doc = dry(&["param", "set", "c1", "transform.position", "0.25,0.75"]);
    assert_eq!(doc["resolved"]["value"], json!([0.25, 0.75]));
    let doc = dry(&["param", "set", "c1", "effects.fx1.radius", "12px"]);
    assert_eq!(doc["resolved"]["value"], 12.0);
    let doc = dry(&["param", "set", "g1", "slots.title", "Hi there"]);
    assert_eq!(doc["resolved"]["value"], "Hi there");
    let doc = dry(&["param", "set", "c1", "blend", "--reset"]);
    assert_eq!(doc["resolved"]["value"], Value::Null);
}

#[test]
fn bad_value_errors_name_the_spec_range() {
    let e = refused(
        &["param", "set", "g1", "opacity", "2"],
        3,
        "INVALID_RANGE",
        "opacity",
    );
    assert_eq!(e["details"]["path"], "opacity");
    assert_eq!(e["details"]["min"], 0.0);
    assert_eq!(e["details"]["max"], 1.0);
    let e = refused(
        &["param", "set", "g1", "opacity", "lots"],
        3,
        "PARAM_TYPE",
        "e.g.",
    );
    assert_eq!(e["details"]["path"], "opacity");
    let e = refused(
        &["param", "set", "c1", "opacty", "1"],
        3,
        "PARAM_UNKNOWN",
        "",
    );
    assert!(
        e["details"]["alternatives"]
            .as_array()
            .unwrap()
            .contains(&json!("opacity"))
    );
    refused(
        &["param", "set", "g1", "slots.subtitle", "x"],
        3,
        "SLOT_UNKNOWN",
        "",
    );
    refused(
        &["param", "set", "c9", "opacity", "1"],
        3,
        "NOT_FOUND",
        "fin view",
    );
    refused(&["param", "set", "c1", "opacity"], 2, "USAGE", "usage");
}

#[test]
fn keyframe_set_and_remove() {
    let doc = dry(&[
        "keyframe", "set", "c1", "opacity", "--at", "f15", "0.5", "--interp", "easeOut",
    ]);
    // An insert echoes the id the dry run mints (the snapshot's keys are kf1@0 and kf2@1).
    assert_eq!(doc["bindings"], json!({ "$kf0": "kf3" }));
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "path": "opacity", "key": "kf3", "at": "1/2", "value": 0.5,
                "interp": { "type": "bezier", "x1": 0.0, "y1": 0.0, "x2": 0.58, "y2": 1.0 } })
    );
    let doc = dry(&[
        "keyframe",
        "set",
        "c1",
        "transform.scale",
        "--at",
        "0",
        "2,2",
    ]);
    assert_eq!(doc["resolved"]["interp"], json!({ "type": "linear" }));
    let doc = dry(&["keyframe", "remove", "c1", "opacity", "--at", "1s"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "path": "opacity", "key": "kf2", "at": "1" })
    );
    refused(
        &["keyframe", "set", "c1", "blend", "--at", "0", "multiply"],
        3,
        "PARAM_NOT_ANIMATABLE",
        "",
    );
    refused(
        &[
            "keyframe", "set", "c1", "opacity", "--at", "0", "1", "--interp", "wobbly",
        ],
        2,
        "USAGE",
        "easeInOut",
    );
    // Static set of an animated path.
    refused(
        &["param", "set", "c1", "opacity", "1"],
        3,
        "PARAM_ANIMATED",
        "",
    );
}

/// Spec §5.12.3: a key named by id is edited in place, moved by `--at`, or removed; a time
/// another key holds is `KEYFRAME_EXISTS` (exit 3).
#[test]
fn keyframe_by_key() {
    // --at names an existing key: it is edited and keeps its id.
    let doc = dry(&["keyframe", "set", "c1", "opacity", "--at", "1s", "0.25"]);
    assert_eq!(doc["bindings"], json!({}));
    assert_eq!(doc["resolved"]["key"], "kf2");
    // --key alone keeps the key's time, echoed.
    let doc = dry(&["keyframe", "set", "c1", "opacity", "--key", "kf2", "0.75"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "path": "opacity", "key": "kf2", "at": "1", "value": 0.75,
                "interp": { "type": "linear" } })
    );
    // --key with --at moves it.
    let doc = dry(&[
        "keyframe", "set", "c1", "opacity", "--key", "kf2", "--at", "3s", "0.75",
    ]);
    assert_eq!(doc["resolved"]["key"], "kf2");
    assert_eq!(doc["resolved"]["at"], "3");
    let doc = dry(&["keyframe", "remove", "c1", "opacity", "--key", "kf1"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "path": "opacity", "key": "kf1", "at": "0" })
    );
    let e = refused(
        &[
            "keyframe", "set", "c1", "opacity", "--key", "kf2", "--at", "0", "0.5",
        ],
        3,
        "KEYFRAME_EXISTS",
        "kf1",
    );
    assert_eq!(e["details"]["existing"], "kf1", "{e}");
    assert_eq!(e["details"]["key"], "kf2", "{e}");
    refused(
        &["keyframe", "set", "c1", "opacity", "--key", "kf9", "0.5"],
        3,
        "NOT_FOUND",
        "",
    );
    refused(
        &["keyframe", "remove", "c1", "opacity", "--key", "kf9"],
        3,
        "NOT_FOUND",
        "",
    );
}

#[test]
fn keyframe_needs_at_or_key() {
    let e = refused(
        &["keyframe", "set", "c1", "opacity", "0.5"],
        2,
        "USAGE",
        "--key kf3",
    );
    assert_eq!(e["details"]["fields"], json!(["at", "key"]));
    refused(
        &["keyframe", "remove", "c1", "opacity"],
        2,
        "USAGE",
        "--at 2s",
    );
    let e = refused(
        &[
            "keyframe", "remove", "c1", "opacity", "--key", "kf1", "--at", "0",
        ],
        2,
        "USAGE",
        "--key kf3",
    );
    assert!(e["message"].as_str().unwrap().contains("not both"), "{e}");
}

#[test]
fn effect_add_remove_move() {
    let doc = dry(&[
        "effect",
        "add",
        "c1",
        "blur",
        "--set",
        "radius=8px",
        "--index",
        "0",
    ]);
    assert_eq!(doc["bindings"], json!({ "$fx": "fx3" }));
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "kind": "blur", "effect": "$fx", "index": 0, "params": { "radius": 8.0 } })
    );
    let doc = dry(&["effect", "move", "c1", "fx2", "--index", "0"]);
    assert_eq!(
        doc["resolved"],
        json!({ "item": "c1", "effect": "fx2", "index": 0 })
    );
    let doc = dry(&["effect", "remove", "c1", "fx1"]);
    assert_eq!(doc["resolved"], json!({ "item": "c1", "effect": "fx1" }));
    refused(
        &["effect", "add", "c1", "glow"],
        3,
        "PARAM_UNKNOWN",
        "colorAdjust",
    );
    refused(
        &["effect", "add", "c1", "blur", "--set", "radius=-1"],
        3,
        "INVALID_RANGE",
        "radius",
    );
    refused(
        &["effect", "add", "c1", "blur", "--set", "radius"],
        2,
        "USAGE",
        "--set",
    );
    refused(&["effect", "remove", "c1", "fx9"], 3, "NOT_FOUND", "");
}

#[test]
fn style_add_set_remove_ls() {
    let doc = dry(&[
        "style",
        "add",
        "--name",
        "Big",
        "--from",
        "preset:bold",
        "--set",
        "text.size=96px",
    ]);
    assert_eq!(doc["bindings"], json!({ "$style": "st2" }));
    // A copy of the built-in (#316): every value, `--set` on top, the zone's area, the origin.
    let set = &doc["resolved"]["set"];
    assert_eq!(
        (&set["text.size"], &set["safeZone"]),
        (&json!(96.0), &json!("tiktok"))
    );
    assert_eq!(set["stroke.width"], 6.0);
    assert_eq!(doc["resolved"]["origin"], "preset:bold");
    assert_eq!(doc["resolved"]["safeArea"]["zone"], "tiktok");
    assert_eq!(doc["resolved"]["font"], "Inter|700|normal");
    // Offline: no pins are planned, and the echo says so.
    assert_eq!(
        doc["resolved"]["fonts"],
        json!({ "planned": [], "measured": false })
    );
    let doc = dry(&["style", "set", "st1", "color", "#FFF"]);
    assert_eq!(doc["resolved"]["value"], "#ffffff");
    assert_eq!(doc["resolved"]["font"], "TestSans|400|normal");
    refused(&["style", "remove", "st1"], 3, "STYLE_IN_USE", "");
    refused(
        &["style", "set", "st1", "text.size", "huge"],
        3,
        "PARAM_TYPE",
        "e.g.",
    );
    let ls = run(&["style", "ls"]);
    assert_eq!(ls.code, 0, "{}", ls.stdout);
    let styles = ls.json["styles"].as_array().unwrap();
    assert_eq!(styles.len(), 1);
    assert_eq!(
        styles[0],
        json!({ "id": "st1", "name": "Mine", "font": "TestSans|400|normal", "pinned": true,
                "size": styles[0]["size"], "safeZone": styles[0]["safeZone"],
                "maxChars": styles[0]["maxChars"], "maxLines": styles[0]["maxLines"],
                "captions": ["cap1"] })
    );
    let presets: Vec<&Value> = ls.json["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["id"])
        .collect();
    assert!(presets.contains(&&json!("preset:bold")), "{presets:?}");
}

#[test]
fn schema_param_lists_the_registry() {
    let all = run(&["schema", "param"]);
    assert_eq!(all.code, 0, "{}", all.stdout);
    let count = all.json["count"].as_u64().unwrap() as usize;
    assert_eq!(count, fin_core::params::specs().len());
    assert_eq!(all.json["params"].as_array().unwrap().len(), count);
    let style = run(&["schema", "param", "--scope", "style", "--path", "text."]);
    let paths: Vec<&str> = style.json["params"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["path"].as_str().unwrap())
        .collect();
    assert!(paths.contains(&"text.family"), "{paths:?}");
    assert!(paths.iter().all(|p| p.starts_with("text.")), "{paths:?}");
    let blur = run(&["schema", "param", "--scope", "blur"]);
    assert!(
        blur.json["params"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["path"] == "blur.radius" && p["unit"] == "px" && p["domain"] == "visual")
    );
    // Audio effects (plan 6C Decision 13) carry their domain; item paths have none.
    let comp = run(&["schema", "param", "--scope", "compressor"]);
    let comp = comp.json["params"].as_array().unwrap();
    assert!(comp.iter().any(|p| p["path"] == "compressor.ratio"));
    assert!(comp.iter().all(|p| p["domain"] == "audio"), "{comp:?}");
    let eq = run(&["schema", "param", "--scope", "eq", "--path", "eq.band8"]);
    assert_eq!(eq.json["count"], 4);
    // Schema 7 (plan 6D Task 4): `fit`, an enum on the pictured kinds, not animatable; the
    // caption style's `animation`.
    let fit = run(&["schema", "param", "--scope", "item", "--path", "fit"]);
    assert_eq!(fit.json["count"], 1);
    let fit = &fit.json["params"][0];
    assert_eq!(fit["type"]["values"], json!(["contain", "cover", "none"]));
    assert_eq!(
        (fit["animatable"].clone(), fit["default"].clone()),
        (json!(false), json!("contain"))
    );
    // Task 4b (Decision 26): `frameBlend`, an enum on clips only, not animatable.
    let fb = run(&["schema", "param", "--scope", "item", "--path", "frameBlend"]);
    assert_eq!(fb.json["count"], 1);
    let fb = &fb.json["params"][0];
    assert_eq!(fb["type"]["values"], json!(["none", "blend"]));
    assert_eq!(
        (fb["animatable"].clone(), fb["default"].clone()),
        (json!(false), json!("none"))
    );
    let anim = run(&["schema", "param", "--scope", "style", "--path", "animation"]);
    assert_eq!(
        anim.json["params"][0]["type"]["values"],
        json!(["none", "pop", "karaoke", "fade", "slideUp"])
    );
    let item = run(&["schema", "param", "--scope", "item", "--path", "opacity"]);
    assert!(item.json["params"][0].get("domain").is_none());
    let captions = run(&["schema", "param", "--scope", "caption"]);
    assert!(captions.json["count"].as_u64().unwrap() > 0);
    let bad = run(&["schema", "param", "--scope", "planet"]);
    assert_eq!(bad.code, 2);
    assert_eq!(bad.json["error"]["code"], "USAGE");
    // The command schema of param.set is still `fin schema param set`.
    let set = run(&["schema", "param", "set"]);
    assert_eq!(set.json["title"], "param.set");
    assert_eq!(run(&["schema", "param.set", "--scope", "style"]).code, 2);
}

#[test]
fn eval_needs_a_server() {
    for args in [
        &["eval", "frame", "--at", "1s"][..],
        &["eval", "audio", "--range", "0..2s"][..],
    ] {
        let e = refused(args, 5, "SERVER_UNAVAILABLE", "finisherd");
        assert_eq!(e["details"]["mode"], "offline");
    }
}

/// `fin project set contentLanguage <tag>|--reset` (sub-project 9 O19): one
/// `project.setContentLanguage`, whose change the diff names; the op's refusals come back with
/// their fix, and a path the project does not have is a usage error naming the ones it has.
#[test]
fn project_set_sets_and_resets_the_content_language() {
    let change = json!([{ "kind": "project", "id": "contentLanguage", "change": "updated",
                          "op": 0, "path": "contentLanguage" }]);
    let doc = dry(&["project", "set", "contentLanguage", "pt-BR"]);
    assert_eq!(
        doc["resolved"],
        json!({ "path": "contentLanguage", "value": "pt-BR" })
    );
    assert_eq!(doc["diff"]["changes"], change);
    let doc = dry(&["project", "set", "contentLanguage", "--reset"]);
    assert_eq!(
        doc["resolved"],
        json!({ "path": "contentLanguage", "value": null })
    );
    assert_eq!(doc["diff"]["changes"], change);
    let e = refused(
        &["project", "set", "contentLanguage", "PT-br"],
        3,
        "INVALID_OP",
        "pt-BR",
    );
    assert_eq!(e["details"]["reason"], "notCanonical");
    let e = refused(
        &["project", "set", "name", "Film"],
        2,
        "USAGE",
        "contentLanguage",
    );
    assert_eq!(e["details"]["path"], "name");
    refused(
        &["project", "set", "contentLanguage", "uk", "--reset"],
        2,
        "USAGE",
        "",
    );
    refused(&["project", "set", "contentLanguage"], 2, "USAGE", "");
}

/// The synopsis names the argument as the other setters' do (`<path>`): `<contentLanguage>`
/// read as the place of the language itself.
#[test]
fn project_set_synopsis_names_the_path_argument() {
    let help = run(&["help", "project"]);
    assert_eq!(help.code, 0, "{}", help.stdout);
    let commands = help.json["commands"].as_array().unwrap();
    let set = commands
        .iter()
        .find(|c| c["name"] == "project.set")
        .expect("project.set is listed");
    assert_eq!(set["synopsis"], "fin project set <path> (<value>|--reset)");
}
