//! `fin-plugin validate` holds a pack's caption styles and font catalogs to the host's own
//! checks (8A Task 12c), offline: a publisher finds a bad style or catalog, or a catalog that
//! would not merge into the built-in one, before publishing rather than at install.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

const BUILTIN: &str = include_str!("../../fin-fonts/catalog/catalog.json");

/// Runs `fin-plugin validate <dir>`: the exit code and the document (stdout, else stderr).
fn validate(dir: &Path) -> (i32, Value) {
    let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
        .arg("validate")
        .arg(dir)
        // Offline: nothing it does may need a network or a server.
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .env("FIN_SERVER_DATA", dir.join("no-server"))
        .output()
        .unwrap();
    let code = o.status.code().unwrap();
    let text = if code == 0 { o.stdout } else { o.stderr };
    (code, serde_json::from_slice(&text).unwrap())
}

fn scaffold(root: &Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
        .args(["new", "content"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    dir
}

fn manifest(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join("finisher-plugin.json")).unwrap()).unwrap()
}

fn write_json(dir: &Path, rel: &str, v: &Value) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, serde_json::to_vec_pretty(v).unwrap()).unwrap();
}

/// The first problem's details (the error lists every problem; these have one each).
fn problem(doc: &Value) -> &Value {
    assert_eq!(doc["code"], "PLUGIN_MANIFEST_INVALID", "{doc}");
    &doc["details"]["problems"][0]["details"]
}

/// A catalog of one entry: the built-in `noto-sans` (a static font, not a variable one) as
/// `id`; with `fresh`, under its own family and a SHA-256 of its own.
fn catalog(id: &str, fresh: Option<u8>) -> Value {
    let builtin: Value = serde_json::from_str(BUILTIN).unwrap();
    let mut entry = builtin["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == "noto-sans")
        .unwrap()
        .clone();
    entry["id"] = json!(id);
    if let Some(seed) = fresh {
        let family = format!("Acme {id}");
        entry["family"] = json!(family);
        for (k, style) in entry["styles"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let file = &mut style["file"];
            file["sha256"] = json!(format!("{seed:02x}{k:02x}").repeat(16));
            file["faces"][0]["family"] = json!(family);
        }
    }
    json!({ "catalogVersion": builtin["catalogVersion"], "fallback": [], "entries": [entry] })
}

/// A pack contributing these catalogs (`fonts/<i>.json`) beside its scaffolded style.
fn with_catalogs(dir: &Path, catalogs: &[Value]) {
    let mut m = manifest(dir);
    let list: Vec<Value> = (0..catalogs.len())
        .map(|i| json!({ "file": format!("fonts/{i}.json") }))
        .collect();
    m["contributes"]["fontCatalogs"] = json!(list);
    // The scaffold requires its features (arch D39): the new kind joins them.
    m["requires"] = json!(["kind:captionStyles", "kind:fontCatalogs"]);
    write_json(dir, "finisher-plugin.json", &m);
    for (i, c) in catalogs.iter().enumerate() {
        write_json(dir, &format!("fonts/{i}.json"), c);
    }
}

#[test]
fn fin_plugin_validate_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = scaffold(tmp.path(), "fine");
    with_catalogs(
        &dir,
        &[
            catalog("acme-sans", Some(1)),
            catalog("acme-serif", Some(2)),
        ],
    );
    let (code, doc) = validate(&dir);
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc["ok"], true);
}

#[test]
fn caption_styles_get_the_hosts_check() {
    let tmp = tempfile::tempdir().unwrap();
    let style: Value = serde_json::from_slice(
        &std::fs::read(scaffold(tmp.path(), "base").join("styles/default.json")).unwrap(),
    )
    .unwrap();
    for (name, change) in [
        ("unknown-key", json!({ "shadow": true })),
        ("bad-colour", json!({ "color": "white" })),
        ("an-id", json!({ "id": "st1" })),
        ("too-many-lines", json!({ "maxLines": 99 })),
    ] {
        let dir = scaffold(tmp.path(), name);
        let mut bad = style.clone();
        for (k, v) in change.as_object().unwrap() {
            bad[k] = v.clone();
        }
        write_json(&dir, "styles/default.json", &bad);
        let (code, doc) = validate(&dir);
        assert_eq!(code, 3, "{name}: {doc}");
        let d = problem(&doc);
        assert_eq!(d["reason"], "captionStyle", "{name}: {doc}");
        assert_eq!(d["path"], "/contributes/captionStyles/0/file", "{name}");
    }
}

#[test]
fn font_catalogs_get_the_hosts_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let mut nc = catalog("acme-nc", Some(3));
    nc["entries"][0]["licence"]["spdx"] = json!("CC-BY-NC-4.0");
    let mut moving = catalog("acme-moving", Some(4));
    moving["entries"][0]["styles"][0]["sources"][0]["url"] =
        json!("https://example.com/latest/a.ttf");
    for (name, c) in [
        ("nc", nc),
        ("moving", moving),
        ("not-a-catalog", json!({ "entries": 1 })),
    ] {
        let dir = scaffold(tmp.path(), name);
        with_catalogs(&dir, &[c]);
        let (code, doc) = validate(&dir);
        assert_eq!(code, 3, "{name}: {doc}");
        assert_eq!(problem(&doc)["reason"], "fontCatalog", "{name}: {doc}");
    }
}

#[test]
fn font_catalogs_must_merge_into_the_built_in_one() {
    let tmp = tempfile::tempdir().unwrap();
    // The built-in file under a new id and family (its own family would be taken first).
    let mut copy = catalog("acme-copy", None);
    copy["entries"][0]["family"] = json!("Acme Copy");
    for style in copy["entries"][0]["styles"].as_array_mut().unwrap() {
        style["file"]["faces"][0]["family"] = json!("Acme Copy");
    }
    // Review H1: a face (or an entry) named like a built-in family would win new pins for it.
    let mut shadow = catalog("acme-shadow", Some(9));
    shadow["entries"][0]["styles"][0]["file"]["faces"][0]["family"] = json!("Inter");
    let mut shadow_entry = catalog("acme-shadow-entry", Some(10));
    shadow_entry["entries"][0]["family"] = json!("noto sans");
    // A built-in id; the built-in file under a new id; the pack's own file listed twice.
    for (name, catalogs, index, reason, rule) in [
        (
            "taken-id",
            vec![catalog("inter", Some(5))],
            0,
            "catalogIdTaken",
            "catalogIdTaken",
        ),
        ("builtin-file", vec![copy], 0, "catalogMerge", "unique"),
        (
            "shadow-face-family",
            vec![shadow],
            0,
            "catalogIdTaken",
            "catalogIdTaken",
        ),
        (
            "shadow-entry-family",
            vec![shadow_entry],
            0,
            "catalogIdTaken",
            "catalogIdTaken",
        ),
        (
            "twice",
            vec![catalog("acme-a", Some(6)), catalog("acme-b", Some(6))],
            1,
            "catalogMerge",
            "unique",
        ),
        (
            "same-id",
            vec![catalog("acme-a", Some(7)), catalog("acme-a", Some(8))],
            1,
            "catalogIdTaken",
            "catalogIdTaken",
        ),
    ] {
        let dir = scaffold(tmp.path(), name);
        with_catalogs(&dir, &catalogs);
        let (code, doc) = validate(&dir);
        assert_eq!(code, 3, "{name}: {doc}");
        let d = problem(&doc);
        assert_eq!(d["reason"], reason, "{name}: {doc}");
        assert_eq!(d["rule"], rule, "{name}: {doc}");
        assert_eq!(
            d["path"],
            format!("/contributes/fontCatalogs/{index}/file"),
            "{name}"
        );
        assert_eq!(d["file"], format!("fonts/{index}.json"), "{name}");
    }
}

/// 6E Task 2b: a pack's format templates get the host's own parser (`template::parse`), not the
/// structural check: a backend name is an unknown field, refused before publishing.
#[test]
fn format_templates_get_the_hosts_parser() {
    let tmp = tempfile::tempdir().unwrap();
    let first_party: Value = serde_json::from_str(include_str!(
        "../../../resources/plugins/bundled/formats/templates/av1-web.json"
    ))
    .unwrap();
    let pack = |name: &str, template: &Value| {
        let dir = scaffold(tmp.path(), name);
        let mut m = manifest(&dir);
        m["contributes"]["formatTemplates"] = json!(["templates/web.json"]);
        // The scaffold requires its features (arch D39): the new kind joins them.
        m["requires"] = json!(["kind:captionStyles", "kind:formatTemplates"]);
        write_json(&dir, "finisher-plugin.json", &m);
        write_json(&dir, "templates/web.json", template);
        validate(&dir)
    };
    let mut fine = first_party.clone();
    fine["name"] = json!("web");
    let (code, doc) = pack("fine", &fine);
    assert_eq!(code, 0, "{doc}");
    let mut backend = fine.clone();
    backend["video"]["backend"] = json!("svt-av1");
    let (code, doc) = pack("backend", &backend);
    assert_eq!(code, 3, "{doc}");
    let d = problem(&doc);
    assert_eq!(d["reason"], "formatTemplate", "{doc}");
    assert_eq!(d["path"], "/contributes/formatTemplates/0", "{doc}");
    let message = doc["details"]["problems"][0]["message"].as_str().unwrap();
    assert!(message.contains("unknown field `backend`"), "{message}");
}

#[test]
fn validate_names_the_feature_to_require() {
    // Arch D39 (#300): a kind added without its id in `requires` is `featureUndeclared`, naming
    // the id to add.
    let tmp = tempfile::tempdir().unwrap();
    let dir = scaffold(tmp.path(), "pack");
    let mut m = manifest(&dir);
    m["contributes"]["formatTemplates"] = json!(["templates/web.json"]);
    write_json(&dir, "finisher-plugin.json", &m);
    write_json(&dir, "templates/web.json", &json!({ "name": "web" }));
    let (code, doc) = validate(&dir);
    assert_ne!(code, 0, "{doc}");
    let d = problem(&doc);
    assert_eq!(d["reason"], "featureUndeclared", "{doc}");
    assert_eq!(d["path"], "/requires");
    assert_eq!(d["features"], json!(["kind:formatTemplates"]));
    let msg = doc["details"]["problems"][0]["message"].as_str().unwrap();
    assert!(
        msg.contains("kind:formatTemplates") && msg.contains("requires"),
        "{msg}"
    );
}

#[test]
fn validate_refuses_an_unserved_method() {
    // A typed but unserved host method (`media.frames`, 8D's; `job.submit` is served since 8C
    // Task 16) is not in the host's features, so requiring it is `PLUGIN_HOST_API {missing}`
    // offline too.
    let tmp = tempfile::tempdir().unwrap();
    let dir = scaffold(tmp.path(), "pack");
    let mut m = manifest(&dir);
    m["requires"] = json!(["kind:captionStyles", "call:media.frames"]);
    write_json(&dir, "finisher-plugin.json", &m);
    let (code, doc) = validate(&dir);
    assert_ne!(code, 0, "{doc}");
    let p = &doc["details"]["problems"][0];
    assert_eq!(p["code"], "PLUGIN_HOST_API", "{doc}");
    assert_eq!(p["details"]["missing"], json!(["call:media.frames"]));
}

#[test]
fn theme_font_families_from_installed_plugins_or_declared_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let custom_cat = catalog("acme-custom", Some(11));
    let custom_family = "Acme acme-custom";

    // A theme pack referencing a non-built-in font family.
    let make_theme_pack = |name: &str| {
        let dir = scaffold(tmp.path(), name);
        let mut m = manifest(&dir);
        m["contributes"]["ui"] = json!({
            "themes": [{
                "name": "brand",
                "base": "dark",
                "tokens": { "font-ui": custom_family }
            }]
        });
        m["preview"] = json!(["ui.themes"]);
        m["requires"] = json!(["kind:captionStyles", "kind:ui.themes", "field:preview"]);
        write_json(&dir, "finisher-plugin.json", &m);
        dir
    };

    let has_font_unknown = |doc: &Value| {
        doc["details"]["problems"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| p["details"]["reason"] == "fontFamilyUnknown")
    };

    // Without `--plugins` and without declaring the catalog: `fontFamilyUnknown` is reported.
    let bare = make_theme_pack("theme-bare");
    let (_, doc) = validate(&bare);
    assert!(has_font_unknown(&doc), "expected fontFamilyUnknown: {doc}");

    // Declaring the font catalog in the same pack satisfies the font check.
    let declared = make_theme_pack("theme-declared");
    let mut m = manifest(&declared);
    m["contributes"]["fontCatalogs"] = json!([{ "file": "fonts/0.json" }]);
    m["requires"] = json!([
        "kind:captionStyles",
        "kind:fontCatalogs",
        "kind:ui.themes",
        "field:preview"
    ]);
    write_json(&declared, "finisher-plugin.json", &m);
    write_json(&declared, "fonts/0.json", &custom_cat);
    let (_, doc) = validate(&declared);
    assert!(
        !has_font_unknown(&doc),
        "declared font catalog should satisfy font check: {doc}"
    );

    // Passing `--plugins <plugins-dir>` with an installed content pack that provides the catalog
    // satisfies the font check too (matching `plan()`'s StoreChecks rule).
    let plugins_dir = tmp.path().join("server/plugins");
    let installed_pkg = plugins_dir.join("store/@acme/fonts/1.0.0-000000000000");
    let font_pack = scaffold(tmp.path(), "installed-fonts");
    with_catalogs(&font_pack, &[custom_cat]);
    let mut fm = manifest(&font_pack);
    fm["id"] = json!("@acme/fonts");
    write_json(&font_pack, "finisher-plugin.json", &fm);
    std::fs::create_dir_all(installed_pkg.parent().unwrap()).unwrap();
    std::fs::rename(&font_pack, &installed_pkg).unwrap();

    let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
        .args(["validate"])
        .arg(&bare)
        .args(["--plugins"])
        .arg(&plugins_dir)
        .env("HTTPS_PROXY", "http://127.0.0.1:9")
        .output()
        .unwrap();
    let text = if o.status.success() {
        o.stdout
    } else {
        o.stderr
    };
    let doc: Value = serde_json::from_slice(&text).unwrap();
    assert_ne!(
        doc["code"], "USAGE",
        "--plugins must be accepted by validate: {doc}"
    );
    assert!(
        !has_font_unknown(&doc),
        "installed pack in --plugins should satisfy font check: {doc}"
    );
}

#[test]
fn validate_emits_ui_only_sole_warning() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("ui-sole");
    let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
        .args(["new", "code"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));

    // Sole read-only `ui`-only command -> `fin-plugin validate` succeeds and emits `uiOnlySole`.
    let mut m = manifest(&dir);
    m["messages"] = json!("i18n");
    m["locales"] = json!(["en"]);
    m["requires"] = json!(["kind:commands", "field:commands[].audience"]);
    m["contributes"]["commands"] = json!([{
        "name": "inspect-ui",
        "title": "cmd.inspect",
        "args": { "type": "object", "additionalProperties": false },
        "writes": false,
        "audience": ["ui"]
    }]);
    write_json(&dir, "finisher-plugin.json", &m);
    write_json(&dir, "i18n/en.json", &json!({ "cmd.inspect": "Inspect" }));

    let (code, doc) = validate(&dir);
    assert_eq!(code, 0, "{doc}");
    assert_eq!(doc["ok"], true);
    let warns = doc["warnings"].as_array().expect("warnings array");
    assert_eq!(warns.len(), 1, "{doc}");
    assert_eq!(warns[0]["code"], "uiOnlySole");
    assert_eq!(warns[0]["details"]["command"], "inspect-ui");

    // Adding an agent-callable read command suppresses the warning.
    m["contributes"]["commands"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "name": "inspect-data",
            "title": "cmd.inspect",
            "args": { "type": "object", "additionalProperties": false },
            "writes": false
        }));
    write_json(&dir, "finisher-plugin.json", &m);
    let (code, doc) = validate(&dir);
    assert_eq!(code, 0, "{doc}");
    assert!(doc.get("warnings").is_none(), "{doc}");
}

/// A code plugin scaffold in `root/name`.
fn scaffold_code(root: &Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
        .args(["new", "code"])
        .arg(&dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    dir
}

#[test]
fn fin_plugin_validate_prints_parity() {
    // U7 and the accessibility lint (plan 8K Task 6; fc §5.1, §5.16): a pane's button reaching a
    // writer hidden from agents, and a tool without a label, are printed with their details.
    let tmp = tempfile::tempdir().unwrap();
    let dir = scaffold_code(tmp.path(), "glue");
    let mut m = manifest(&dir);
    let args = json!({ "type": "object", "additionalProperties": false, "properties": {
        "rect": { "type": "object", "additionalProperties": false, "properties": {
            "x": { "type": "number" }, "y": { "type": "number" }, "w": { "type": "number" }, "h": { "type": "number" }
        } }
    } });
    m["contributes"] = json!({
        "commands": [{ "name": "paint", "title": "cmd.paint", "writes": true, "audience": ["ui"], "args": args }],
        "ui": { "surfaces": { "panes": [{ "id": "main", "title": "pane.main", "tree": [
            { "type": "button", "label": "btn.paint", "command": { "name": "paint" } }
        ] }] } }
    });
    m["messages"] = json!("i18n");
    m["locales"] = json!(["en"]);
    write_json(
        &dir,
        "i18n/en.json",
        &json!({ "cmd.paint": "Paint", "pane.main": "Main", "btn.paint": "Paint" }),
    );
    write_json(&dir, "finisher-plugin.json", &m);
    let (code, doc) = validate(&dir);
    assert_ne!(code, 0, "{doc}");
    let problems = doc["details"]["problems"].as_array().unwrap();
    let parity = problems
        .iter()
        .find(|p| p["code"] == "UI_AGENT_PARITY")
        .unwrap_or_else(|| panic!("{doc}"));
    assert_eq!(parity["details"]["surface"], "main", "{doc}");
    assert_eq!(parity["details"]["command"], "paint", "{doc}");
    assert_eq!(
        parity["details"]["path"],
        "/contributes/ui/surfaces/panes/0/tree/0/command/name"
    );
    assert!(
        parity["message"].as_str().unwrap().contains("agent"),
        "{parity}"
    );
    // The summary names every code, so a refusal by U7 is not hidden behind the first problem.
    let summary = doc["message"].as_str().unwrap();
    assert!(summary.contains("UI_AGENT_PARITY"), "{summary}");

    // A tool without a label: `UI_LABEL_MISSING {surface}`.
    m["contributes"]["ui"] = json!({ "tools": [{
        "id": "paint", "title": "cmd.paint", "icon": "crop", "on": "preview", "gesture": "rect",
        "space": "canvas", "commit": { "command": "paint" }, "cursor": "crosshair"
    }] });
    write_json(&dir, "finisher-plugin.json", &m);
    let (code, doc) = validate(&dir);
    assert_ne!(code, 0, "{doc}");
    let p = &doc["details"]["problems"][0];
    assert_eq!(p["code"], "UI_LABEL_MISSING", "{doc}");
    assert_eq!(p["details"]["surface"], "paint", "{doc}");
    assert_eq!(p["details"]["path"], "/contributes/ui/tools/0", "{doc}");
}

#[test]
fn fin_plugin_validate_prints_lint_warnings() {
    // A valid pack carries the install lints' warnings beside `ok`; with none, `warnings` is
    // left out (as for `uiOnlySole`).
    let tmp = tempfile::tempdir().unwrap();
    let dir = scaffold(tmp.path(), "pack");
    let (code, doc) = validate(&dir);
    assert_eq!(code, 0, "{doc}");
    assert!(doc.get("warnings").is_none(), "{doc}");
}

/// 8H Task 3: a pack shader's `naga` error is printed at its file, line and column, with the
/// shader kinds announced by `--features` (no host draws them yet).
#[test]
fn validate_prints_naga_span() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("glow");
    std::fs::create_dir_all(dir.join("shaders")).unwrap();
    write_json(
        &dir,
        "finisher-plugin.json",
        &json!({
            "manifestVersion": 1,
            "id": "@acme/glow",
            "version": "1.0.0",
            "kind": "content",
            "hostApi": "^1.0",
            "requires": ["kind:effects"],
            "license": "MIT",
            "publisher": { "name": "Acme" },
            "contributes": {
                "effects": [{ "kind": "glow", "wgsl": "shaders/glow.wgsl", "stageAbi": 1 }]
            }
        }),
    );
    std::fs::write(
        dir.join("shaders/glow.wgsl"),
        "@fragment\nfn main(@builtin(position) p: vec4f) -> @location(0) vec4f {\n    return nope;\n}\n",
    )
    .unwrap();
    let run = |extra: &[&str]| {
        let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
            .arg("validate")
            .arg(&dir)
            .args(extra)
            .env("FIN_SERVER_DATA", dir.join("no-server"))
            .output()
            .unwrap();
        let text = if o.status.success() {
            o.stdout
        } else {
            o.stderr
        };
        (
            o.status.code().unwrap(),
            serde_json::from_slice::<Value>(&text).unwrap(),
        )
    };
    // Without the kind announced, the host refuses the pack, naming the kind.
    let (code, doc) = run(&[]);
    assert_ne!(code, 0);
    assert!(doc.to_string().contains("kind:effects"), "{doc}");
    let (code, doc) = run(&["--features", "kind:effects"]);
    assert_ne!(code, 0);
    let d = problem(&doc);
    assert_eq!(d["reason"], "stageSource", "{doc}");
    assert_eq!(
        (d["file"].as_str(), d["line"].as_u64(), d["column"].as_u64()),
        (Some("shaders/glow.wgsl"), Some(3), Some(12))
    );
    let message = doc["message"].as_str().unwrap();
    assert!(message.contains("shaders/glow.wgsl:3:12: "), "{message}");
}

#[test]
fn luts_get_the_hosts_parser() {
    let tmp = tempfile::tempdir().unwrap();
    let pack = |name: &str, cube: &str| {
        let dir = tmp.path().join(name);
        write_json(
            &dir,
            "finisher-plugin.json",
            &json!({
                "manifestVersion": 1,
                "id": "@acme/looks",
                "version": "1.0.0",
                "kind": "content",
                "hostApi": "^1.0",
                "requires": ["kind:luts"],
                "license": "MIT",
                "publisher": { "name": "Acme" },
                "contributes": { "luts": [{ "name": "warm", "file": "luts/warm.cube" }] }
            }),
        );
        std::fs::create_dir_all(dir.join("luts")).unwrap();
        std::fs::write(dir.join("luts/warm.cube"), cube).unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_fin-plugin"))
            .arg("validate")
            .arg(&dir)
            .args(["--features", "kind:luts"])
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env("FIN_SERVER_DATA", dir.join("no-server"))
            .output()
            .unwrap();
        let code = o.status.code().unwrap();
        let text = if code == 0 { o.stdout } else { o.stderr };
        (code, serde_json::from_slice::<Value>(&text).unwrap())
    };
    let (code, doc) = pack(
        "fine",
        "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
    );
    assert_eq!(code, 0, "{doc}");
    // A size and no table: the real `.cube` parser's `rowCount`, not a keyword match.
    let (code, doc) = pack("short", "LUT_3D_SIZE 2\n");
    assert_eq!(code, 3, "{doc}");
    let d = problem(&doc);
    assert_eq!(d["reason"], "lut", "{doc}");
    assert_eq!(d["path"], "/contributes/luts/0/file", "{doc}");
    let message = doc["details"]["problems"][0]["message"].as_str().unwrap();
    assert!(message.contains("LUT_INVALID rowCount"), "{message}");
}

/// `fin-plugin validate` reads the folder as the server does (`--plugin-dir`, an installed
/// package): through no link below it (8K Task 7). A named file that is a link is `fileMissing`
/// naming the link and saying to build or copy it into the package; a linked manifest is refused.
#[cfg(unix)]
#[test]
fn validate_reads_no_link_below_the_folder() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = scaffold(tmp.path(), "linked");
    assert_eq!(validate(&dir).0, 0);

    let outside = tmp.path().join("default.json");
    std::fs::rename(dir.join("styles/default.json"), &outside).unwrap();
    symlink(&outside, dir.join("styles/default.json")).unwrap();
    let (code, doc) = validate(&dir);
    assert_eq!(code, 3, "{doc}");
    let d = &doc["details"]["problems"][0];
    assert_eq!(d["details"]["reason"], "fileMissing", "{doc}");
    assert_eq!(d["details"]["link"], "styles/default.json", "{doc}");
    assert!(
        d["message"].as_str().unwrap().contains("through a link"),
        "{doc}"
    );
    std::fs::remove_file(dir.join("styles/default.json")).unwrap();
    std::fs::rename(&outside, dir.join("styles/default.json")).unwrap();
    assert_eq!(validate(&dir).0, 0);

    let manifest = dir.join("finisher-plugin.json");
    let moved = tmp.path().join("manifest.json");
    std::fs::rename(&manifest, &moved).unwrap();
    symlink(&moved, &manifest).unwrap();
    let (code, doc) = validate(&dir);
    assert_eq!(code, 3, "{doc}");
    assert_eq!(doc["details"]["reason"], "link", "{doc}");

    // Another spelling of the manifest: where the volume folds case (APFS, NTFS) it would resolve,
    // and the server calls it missing, so `validate` does too.
    std::fs::remove_file(&manifest).unwrap();
    std::fs::rename(&moved, dir.join("Finisher-Plugin.json")).unwrap();
    if manifest.exists() {
        let (code, doc) = validate(&dir);
        assert_eq!(code, 3, "{doc}");
        assert_eq!(doc["details"]["reason"], "missing", "{doc}");
    }
}
