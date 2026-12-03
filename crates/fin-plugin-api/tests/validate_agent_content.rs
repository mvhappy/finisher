//! `roles`, `prompts` and `skills` typed and validated in manifests (8J Task 8; plugins-first-class
//! §3.2): each listed file is parsed with the definitions' own checks at install validation, a
//! name is `[a-z0-9][a-z0-9-]{0,63}` and once per kind, and a host without the `kind:` id still
//! refuses the key (`PLUGIN_CONTRIBUTION_UNSUPPORTED`). `rubrics` stay unsupported until
//! sub-project 10.

use crate::definitions_corpus;
use crate::support;

use definitions_corpus::{Kind, with_patch};
use fin_plugin_api::features::Feature;
use fin_plugin_api::{
    ContributionKind as K, Invalid, Manifest, SourceClass, ValidateCtx, host_features,
};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

const KINDS: [K; 3] = [K::Roles, K::Prompts, K::Skills];

/// A host that consumes the three agent-content kinds (as Tasks 9 to 11 make it).
fn consuming() -> ValidateCtx<'static> {
    let mut c = ctx(SourceClass::Registry);
    c.features
        .extend(KINDS.iter().map(|k| Feature::Kind(*k).id()));
    c
}

fn skill(slug: &str, extra: &str) -> String {
    format!(
        "---\nslug: {slug}\ntitle: A skill\nsummary: What it is for.\nversion: 1\n---\n\n## Use\n\n{extra}\n"
    )
}

fn role(name: &str) -> String {
    with_patch(Kind::Role, json!({ "name": name, "spawn": null }))
}

fn prompt(name: &str) -> String {
    with_patch(Kind::Prompt, json!({ "name": name }))
}

/// A content pack of one role, one prompt and one skill, the files they name, and `requires`.
fn pack() -> (Value, MemFiles) {
    let mut v = fixture("content-pack");
    v["contributes"] = json!({
        "roles": ["roles/editor.json"],
        "prompts": ["prompts/make-shorts.json"],
        "skills": ["skills/timeline-basics.md"],
    });
    v["requires"] = json!(["kind:roles", "kind:prompts", "kind:skills"]);
    let files = MemFiles::full()
        .with("roles/editor.json", role("editor").as_bytes())
        .with("prompts/make-shorts.json", prompt("make-shorts").as_bytes())
        .with(
            "skills/timeline-basics.md",
            skill("timeline-basics", "x").as_bytes(),
        );
    (v, files)
}

fn errors(v: &Value, files: &MemFiles, c: &ValidateCtx) -> Vec<Invalid> {
    check_with(v, files, c).err().unwrap_or_default()
}

#[test]
fn a_valid_pack_is_accepted() {
    let (v, files) = pack();
    let m = check_with(&v, &files, &consuming()).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        m.contributes.roles.as_deref(),
        Some(&["roles/editor.json".to_string()][..])
    );
}

#[test]
fn rubrics_still_unsupported() {
    // `rubrics` comes with sub-project 10 (fc §8.1): refused even by a host consuming the rest.
    let (v, files) = pack();
    let v = set(v, "/contributes/rubrics", json!(["rubrics/a.json"]));
    let errs = errors(&v, &files.with("rubrics/a.json", b"{}"), &consuming());
    let rubrics: Vec<_> = errs
        .iter()
        .filter(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
        .collect();
    assert_eq!(rubrics.len(), 1, "{errs:?}");
    assert_eq!(rubrics[0].details["kind"], json!("rubrics"));
    assert_eq!(rubrics[0].details["feature"], json!("kind:rubrics"));
}

#[test]
fn kinds_still_unsupported_without_feature() {
    // This host has no `kind:roles|prompts|skills` yet (Tasks 9 to 11 add them): the keys are
    // refused by presence, and their files are not read.
    for k in KINDS {
        assert!(
            !host_features().contains(&Feature::Kind(k).id()),
            "{}",
            k.key()
        );
    }
    let (v, files) = pack();
    let errs = errors(&v, &files, &ctx(SourceClass::Registry));
    let unsupported: Vec<_> = errs
        .iter()
        .filter(|e| e.code == "PLUGIN_CONTRIBUTION_UNSUPPORTED")
        .map(|e| (e.details["kind"].clone(), e.details["feature"].clone()))
        .collect();
    assert_eq!(
        unsupported,
        [
            (json!("skills"), json!("kind:skills")),
            (json!("prompts"), json!("kind:prompts")),
            (json!("roles"), json!("kind:roles")),
        ]
    );
    // A bad role in it is not reported: the kind is not consumed.
    let files = files.with("roles/editor.json", b"{");
    assert!(
        errors(&v, &files, &ctx(SourceClass::Registry))
            .iter()
            .all(|e| e.code != "PLUGIN_MANIFEST_INVALID")
    );
}

#[test]
fn requires_lists_kind_roles() {
    let (v, files) = pack();
    for k in KINDS {
        let id = format!("kind:{}", k.key());
        let list: Vec<&str> = ["kind:roles", "kind:prompts", "kind:skills"]
            .into_iter()
            .filter(|x| *x != id)
            .collect();
        let errs = errors(
            &set(v.clone(), "/requires", json!(list)),
            &files,
            &consuming(),
        );
        let undeclared: Vec<_> = errs
            .iter()
            .filter(|e| e.reason() == Some("featureUndeclared"))
            .collect();
        assert_eq!(undeclared.len(), 1, "{id}: {errs:?}");
        assert_eq!(undeclared[0].details["features"], json!([id]));
    }
}

#[test]
fn agent_facing_true_for_pack() {
    let (v, files) = pack();
    let m: Manifest = check_with(&v, &files, &consuming()).unwrap();
    assert!(m.agent_facing());
    assert_eq!(m.contributes.kinds(), [K::Skills, K::Prompts, K::Roles]);
    // Each kind alone is agent-facing, and a pack of fonts alone is not.
    for (key, kind) in [
        ("roles", K::Roles),
        ("prompts", K::Prompts),
        ("skills", K::Skills),
    ] {
        let mut one = fixture("content-pack");
        one["contributes"] = json!({ key: [] });
        let m: Manifest = serde_json::from_value(one).unwrap();
        assert_eq!(m.contributes.kinds(), [kind]);
        assert!(m.agent_facing(), "{key}");
    }
    let m: Manifest = serde_json::from_value(fixture("content-pack")).unwrap();
    assert!(!m.agent_facing());
}

#[test]
fn pack_with_invalid_role_refused_at_validation() {
    let (v, files) = pack();
    let files = files.with("roles/editor.json", role("Editor").as_bytes());
    let errs = errors(&v, &files, &consuming());
    assert_eq!(errs.len(), 1, "{errs:?}");
    let e = &errs[0];
    assert_eq!(e.code, "PLUGIN_MANIFEST_INVALID");
    assert_eq!(e.details["path"], json!("/contributes/roles/0"));
    assert_eq!(e.details["reason"], json!("role"));
    assert_eq!(e.details["file"], json!("roles/editor.json"));
    let problems = e.details["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0]["field"], json!("name"));
    assert_eq!(problems[0]["reason"], json!("pattern"));
    // A role that the server would refuse for its rules is refused here too.
    let bad = with_patch(
        Kind::Role,
        json!({ "rules": [{ "id": "default.render-long-draft", "effect": "ask", "command": "render" }] }),
    );
    let errs = errors(
        &v,
        &MemFiles::full()
            .with("roles/editor.json", bad.as_bytes())
            .with("prompts/make-shorts.json", prompt("make-shorts").as_bytes())
            .with(
                "skills/timeline-basics.md",
                skill("timeline-basics", "x").as_bytes(),
            ),
        &consuming(),
    );
    assert_eq!(
        errs[0].details["problems"][0]["reason"],
        json!("reservedId")
    );
}

#[test]
fn pack_with_invalid_prompt_or_skill_refused() {
    let (v, files) = pack();
    let bad = with_patch(Kind::Prompt, json!({ "template": "{{nope}}" }));
    let errs = errors(
        &v,
        &files
            .clone()
            .with("prompts/make-shorts.json", bad.as_bytes()),
        &consuming(),
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["path"], json!("/contributes/prompts/0"));
    assert_eq!(errs[0].details["reason"], json!("prompt"));
    assert_eq!(
        errs[0].details["problems"][0]["reason"],
        json!("unknownSlot")
    );

    for (text, field, reason) in [
        ("no front matter".to_string(), "", "missing"),
        (
            "---\nslug: timeline-basics\ntitle: T\nversion: 1\n---\nbody".to_string(),
            "summary",
            "missing",
        ),
        (
            "---\nslug: Timeline\ntitle: T\nsummary: S\nversion: 1\n---\nbody".to_string(),
            "slug",
            "pattern",
        ),
        (
            "---\nslug: timeline-basics\ntitle: T\nsummary: S\nversion: 0\n---\nbody".to_string(),
            "version",
            "range",
        ),
        (
            format!(
                "---\nslug: timeline-basics\ntitle: T\nsummary: {}\nversion: 1\n---\nbody",
                "s".repeat(121)
            ),
            "summary",
            "tooLong",
        ),
        (
            "---\nslug: timeline-basics\ntitle: T\nsummary: S\nversion: 1\n---\n  \n".to_string(),
            "",
            "empty",
        ),
        (
            "---\nslug: timeline-basics\ntitle: T\nsummary: S\nversion: 1\nextra: 1\n---\nbody"
                .to_string(),
            "extra",
            "unknownField",
        ),
    ] {
        let errs = errors(
            &v,
            &files
                .clone()
                .with("skills/timeline-basics.md", text.as_bytes()),
            &consuming(),
        );
        assert_eq!(errs.len(), 1, "{field}: {errs:?}");
        assert_eq!(errs[0].details["path"], json!("/contributes/skills/0"));
        assert_eq!(errs[0].details["reason"], json!("skill"));
        let p = &errs[0].details["problems"][0];
        assert_eq!(
            (p["field"].as_str(), p["reason"].as_str()),
            (Some(field), Some(reason)),
            "{errs:?}"
        );
    }
}

#[test]
fn skill_over_budget_refused() {
    let (v, files) = pack();
    // 1,200 tokens as `guide.ts` counts them (characters / 4, rounded up) for the whole file.
    let head = skill("timeline-basics", "");
    let fits = format!("{head}{}", "a".repeat(4800 - head.len()));
    assert_eq!(fits.len(), 4800);
    let ok = errors(
        &v,
        &files
            .clone()
            .with("skills/timeline-basics.md", fits.as_bytes()),
        &consuming(),
    );
    assert!(ok.is_empty(), "{ok:?}");
    let over = format!("{fits}a");
    let errs = errors(
        &v,
        &files.with("skills/timeline-basics.md", over.as_bytes()),
        &consuming(),
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["reason"], json!("skill"));
    let p = &errs[0].details["problems"][0];
    assert_eq!(
        (p["field"].as_str(), p["reason"].as_str()),
        (Some(""), Some("tooLong"))
    );
    assert!(
        p["message"].as_str().unwrap().contains("1201 tokens"),
        "{p}"
    );
}

#[test]
fn duplicate_local_name_refused() {
    let (v, files) = pack();
    // Two files, one name, per kind.
    for (key, dup, reason, body) in [
        (
            "roles",
            "roles/editor-copy.json",
            "duplicateRole",
            role("editor"),
        ),
        (
            "prompts",
            "prompts/copy.json",
            "duplicatePrompt",
            prompt("make-shorts"),
        ),
        (
            "skills",
            "skills/more/timeline-basics.md",
            "duplicateSkill",
            skill("timeline-basics", "y"),
        ),
    ] {
        let mut v = v.clone();
        v["contributes"][key]
            .as_array_mut()
            .unwrap()
            .push(json!(dup));
        let files = files.clone().with(dup, body.as_bytes());
        let errs = errors(&v, &files, &consuming());
        assert_eq!(errs.len(), 1, "{key}: {errs:?}");
        assert_eq!(errs[0].details["reason"], json!(reason));
        assert_eq!(
            errs[0].details["path"],
            json!(format!("/contributes/{key}/1"))
        );
        assert_eq!(errs[0].details["file"], json!(dup));
    }
    // The same file listed twice is its name twice.
    let mut v2 = v.clone();
    v2["contributes"]["roles"] = json!(["roles/editor.json", "roles/editor.json"]);
    assert_eq!(
        reasons(check_with(&v2, &files, &consuming())),
        ["duplicateRole"]
    );
    // One name across kinds is no clash (a role and a prompt may share it).
    let mut v3 = v;
    v3["contributes"]["prompts"] = json!(["prompts/editor.json"]);
    let files = files.with("prompts/editor.json", prompt("editor").as_bytes());
    assert!(errors(&v3, &files, &consuming()).is_empty());
}

#[test]
fn spawn_names_are_qualified_or_local() {
    let (v, files) = pack();
    let with_spawn = |roles: Value| {
        with_patch(
            Kind::Role,
            json!({ "name": "editor", "spawn": { "roles": roles } }),
        )
    };
    for ok in [
        json!([]),
        json!(["scout", "editor"]),
        json!(["@acme/other:scout"]),
    ] {
        let f = files
            .clone()
            .with("roles/editor.json", with_spawn(ok.clone()).as_bytes());
        assert!(errors(&v, &f, &consuming()).is_empty(), "{ok}");
    }
    for bad in [
        "Scout",
        "@acme:scout",
        "@acme/other:Scout",
        "@acme/other",
        "acme/other:scout",
    ] {
        let f = files
            .clone()
            .with("roles/editor.json", with_spawn(json!([bad])).as_bytes());
        let errs = errors(&v, &f, &consuming());
        assert_eq!(errs.len(), 1, "{bad}: {errs:?}");
        let p = &errs[0].details["problems"][0];
        assert_eq!(p["field"], json!("spawn.roles[0]"), "{bad}");
        assert_eq!(p["reason"], json!("pattern"), "{bad}");
    }
}

#[test]
fn files_must_exist_and_be_small() {
    let (v, files) = pack();
    let errs = errors(
        &v,
        &files.clone().without("roles/editor.json"),
        &consuming(),
    );
    assert_eq!(reasons(Err(errs)), ["fileMissing"]);
    let big = vec![b' '; 256 * 1024 + 1];
    let errs = errors(
        &v,
        &files.with("prompts/make-shorts.json", &big),
        &consuming(),
    );
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["reason"], json!("agentContentSize"));
}

#[test]
fn skill_file_is_named_for_its_slug() {
    // `guide.ts` refuses a topic file not named `<slug>.md`; a pack's would fail at load.
    let (v, files) = pack();
    let files = files.with(
        "skills/timeline-basics.md",
        skill("other-name", "x").as_bytes(),
    );
    let errs = errors(&v, &files, &consuming());
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["reason"], json!("skillFileName"));
}

#[test]
fn skill_reads_as_guide_ts_does() {
    use fin_plugin_api::definitions::{parse_skill, skill_tokens};
    // Every bundled topic parses, with the slug its file name gives.
    let dir = format!(
        "{}/../../apps/finisherd/src/agent/skills",
        env!("CARGO_MANIFEST_DIR")
    );
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "md") {
            let text = std::fs::read_to_string(&p).unwrap();
            let s = parse_skill(&text)
                .unwrap_or_else(|e| panic!("{p:?}: {e:?}"))
                .definition;
            assert_eq!(
                format!("{}.md", s.slug),
                p.file_name().unwrap().to_string_lossy()
            );
            n += 1;
        }
    }
    assert!(n >= 1);
    // CRLF reads as LF.
    let lf = skill("a-skill", "x");
    let crlf = lf.replace('\n', "\r\n");
    assert_eq!(
        parse_skill(&crlf).unwrap().definition,
        parse_skill(&lf).unwrap().definition
    );
    // Tokens count UTF-16 units: a non-BMP character is two.
    assert_eq!(skill_tokens("😀😀"), 1);
    assert_eq!(skill_tokens("😀😀😀"), 2);
    // A repeated key, a non-numeric version and a lone CR or U+FEFF in a value are refused.
    for (text, field, reason) in [
        (
            "---\nslug: a\nslug: b\ntitle: T\nsummary: S\nversion: 1\n---\nx",
            "slug",
            "duplicate",
        ),
        (
            "---\nslug: a\ntitle: T\nsummary: S\nversion: one\n---\nx",
            "version",
            "notInt",
        ),
        (
            "---\nslug: a\ntitle: T\nsummary: S\nversion: 1.0\n---\nx",
            "version",
            "notInt",
        ),
        (
            "---\nslug: a\ntitle: T\u{feff}\nsummary: S\nversion: 1\n---\nx",
            "",
            "pattern",
        ),
        (
            "---\nslug: a\ntitle: T\rU\nsummary: S\nversion: 1\n---\nx",
            "",
            "pattern",
        ),
    ] {
        let p = parse_skill(text).unwrap_err();
        assert_eq!(
            (p.field.as_str(), p.reason.as_str()),
            (field, reason),
            "{text:?}"
        );
    }
}

#[test]
fn non_utf8_file_refused() {
    let (v, files) = pack();
    let files = files.with("skills/timeline-basics.md", &[0xff, 0xfe, 0x41]);
    let errs = errors(&v, &files, &consuming());
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].details["problems"][0]["reason"], json!("notUtf8"));
}
