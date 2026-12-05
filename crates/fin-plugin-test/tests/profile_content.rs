//! The `content` conformance profile (8J Task 15; plugins-first-class §7.3):
//! - every definition validates with its consumer's check (`roles`, `prompts`, `skills`,
//!   `captionStyles`, `fontCatalogs`, `formatTemplates`), including cross-checks inside the pack;
//! - names are qualified (`@publisher/pack:<local>`) and collide with nothing reserved;
//! - referenced message keys exist in `messages/en.json`;
//! - agent-facing text passes the M2 scrubber (no host paths, no control/bidi/zero-width/tag
//!   characters);
//! - the parity example `examples/plugins/agent-content/` passes on CI and its fork passes the
//!   fork test (same report and findings after retargeting the plugin id).

use std::fs;
use std::path::{Path, PathBuf};

use fin_plugin_api::content_ref::ContentRef;
use fin_plugin_test::{Options, Profile, Report};
use serde_json::{Value, json};
use tempfile::TempDir;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn example_dir() -> PathBuf {
    Path::new(ROOT).join("examples/plugins/agent-content")
}

fn run_content(dir: &Path) -> Report {
    let opts = Options {
        profile: Profile::Content,
        ..Options::new(dir)
    };
    fin_plugin_test::run(&opts).unwrap_or_else(|e| panic!("{e}: {}", json!(e.details)))
}

/// Copies a directory tree recursively, rewriting `from` -> `to` in text files when requested.
fn copy_tree(src: &Path, dst: &Path, rewrite: Option<(&str, &str)>) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from_path = entry.path();
        let to_path = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&from_path, &to_path, rewrite);
        } else {
            let bytes = fs::read(&from_path).unwrap();
            if let (Some((old, new)), Ok(text)) = (rewrite, std::str::from_utf8(&bytes)) {
                let swapped = text
                    .replace(old, new)
                    .replace(old.trim_start_matches('@'), new.trim_start_matches('@'));
                fs::write(&to_path, swapped).unwrap();
            } else {
                fs::write(&to_path, bytes).unwrap();
            }
        }
    }
}

fn copy_example(rewrite: Option<(&str, &str)>) -> TempDir {
    let tmp = TempDir::new().unwrap();
    copy_tree(&example_dir(), tmp.path(), rewrite);
    tmp
}

fn edit_json(path: &Path, f: impl FnOnce(&mut Value)) {
    let mut v: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    f(&mut v);
    fs::write(path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

#[test]
fn content_profile_validates_each_definition_with_consumer_check() {
    // 1. Invalid role: unknown tool + reserved default.* rule id.
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("roles/pacer.json"), |v| {
            v["tools"]["allow"] = json!(["fin", "not-a-tool"]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "definition" && f.code == "PLUGIN_MANIFEST_INVALID"),
            "{:?}",
            r.findings
        );
    }

    // 2. Saved prompt whose mode exceeds its own pack role's modeCeiling (consumer check).
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("prompts/tighten-pacing.json"), |v| {
            v["mode"] = json!("auto");
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "definition" && f.code == "CONTENT_MODE_ABOVE_CEILING"),
            "{:?}",
            r.findings
        );
    }

    // 3. Skill over the 1,200-token budget.
    {
        let tmp = copy_example(None);
        let huge = format!(
            "---\nslug: pacing-checks\ntitle: Pacing checks\nsummary: Huge skill.\nversion: 1\n---\n\n{}",
            "word ".repeat(2000)
        );
        fs::write(tmp.path().join("skills/pacing-checks.md"), huge).unwrap();
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| f.check == "definition"),
            "{:?}",
            r.findings
        );
    }

    // 4. Role referencing a missing skill inside its own pack.
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("roles/pacer.json"), |v| {
            v["prompt"]["skills"] = json!(["@example/agent-content:nonexistent-skill"]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "definition" && f.code == "CONTENT_SKILL_UNKNOWN"),
            "{:?}",
            r.findings
        );
    }

    // 5. Invalid caption style refused by fin-core's `parse_style_file` consumer check.
    {
        let tmp = copy_example(None);
        fs::create_dir_all(tmp.path().join("styles")).unwrap();
        fs::write(tmp.path().join("styles/bad.json"), r#"{"notAStyle": true}"#).unwrap();
        edit_json(&tmp.path().join("messages/en.json"), |v| {
            v["styles.bad.title"] = json!("Bad style");
        });
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["requires"] = json!([
                "kind:roles",
                "kind:prompts",
                "kind:skills",
                "kind:captionStyles"
            ]);
            v["contributes"]["captionStyles"] = json!([
                { "name": "bad", "file": "styles/bad.json", "title": "styles.bad.title" }
            ]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "definition" && f.message.contains("styles/bad.json")),
            "{:?}",
            r.findings
        );
    }

    // 6. Empty `{}` font catalog refused by `fin_fonts::FontCatalog::from_json`.
    {
        let tmp = copy_example(None);
        fs::create_dir_all(tmp.path().join("fonts")).unwrap();
        fs::write(tmp.path().join("fonts/catalog.json"), "{}").unwrap();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["requires"] = json!([
                "kind:roles",
                "kind:prompts",
                "kind:skills",
                "kind:fontCatalogs"
            ]);
            v["contributes"]["fontCatalogs"] = json!([{ "file": "fonts/catalog.json" }]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "definition" && f.message.contains("fonts/catalog.json")),
            "{:?}",
            r.findings
        );
    }

    // 7. Empty `{}` format template refused by `fin_media::export::template::parse_bytes`.
    {
        let tmp = copy_example(None);
        fs::create_dir_all(tmp.path().join("templates")).unwrap();
        fs::write(tmp.path().join("templates/empty.json"), "{}").unwrap();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["requires"] = json!([
                "kind:roles",
                "kind:prompts",
                "kind:skills",
                "kind:formatTemplates"
            ]);
            v["contributes"]["formatTemplates"] = json!(["templates/empty.json"]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "definition" && f.message.contains("templates/empty.json")),
            "{:?}",
            r.findings
        );
    }
}

#[test]
fn names_qualified_and_collide_with_nothing_reserved() {
    // 1. Reserved publisher scopes are refused.
    for reserved in [
        "@finisher/agent-content",
        "@fin/agent-content",
        "@official/agent-content",
        "@system/agent-content",
        "@local/user",
        "@dev/agent-content",
    ] {
        let tmp = copy_example(Some(("@example/agent-content", reserved)));
        let r = run_content(tmp.path());
        assert!(!r.ok, "{reserved} should fail");
        assert!(
            r.findings.iter().any(|f| f.check == "names"),
            "{reserved}: {:?}",
            r.findings
        );
    }

    // 2. Reserved `default.` role rule id is refused.
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("roles/pacer.json"), |v| {
            v["rules"] = json!([{ "id": "default.plugin-install", "effect": "deny", "command": "plugin.install" }]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.message.contains("default.")
                    || f.details.to_string().contains("reservedId")),
            "{:?}",
            r.findings
        );
    }

    // 3. Duplicate local role name is refused.
    {
        let tmp = copy_example(None);
        fs::copy(
            tmp.path().join("roles/pacer.json"),
            tmp.path().join("roles/pacer-copy.json"),
        )
        .unwrap();
        edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
            v["contributes"]["roles"] = json!(["roles/pacer.json", "roles/pacer-copy.json"]);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings.iter().any(|f| f.check == "names"),
            "{:?}",
            r.findings
        );
    }

    // 4. Valid pack: every reported definition carries a valid qualified ContentRef id.
    let ok = run_content(&example_dir());
    assert!(ok.ok, "{:?}", ok.findings);
    assert_eq!(ok.content.len(), 3);
    for c in &ok.content {
        let parsed = ContentRef::parse(&c.id).unwrap_or_else(|e| panic!("bad ref {}: {e}", c.id));
        assert_eq!(parsed.id.to_string(), "@example/agent-content");
    }
}

#[test]
fn message_keys_exist() {
    // A caption style referencing a missing message key in `messages/en.json` fails `messages`.
    let tmp = copy_example(None);
    fs::create_dir_all(tmp.path().join("styles")).unwrap();
    // Minimal valid caption style JSON from the bundled pack style format.
    let bundled_style = fs::read(
        Path::new(ROOT).join("resources/plugins/bundled/captions-basic/styles/clean.json"),
    )
    .unwrap();
    fs::write(tmp.path().join("styles/clean.json"), bundled_style).unwrap();
    edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
        v["requires"] = json!([
            "kind:roles",
            "kind:prompts",
            "kind:skills",
            "kind:captionStyles"
        ]);
        v["contributes"]["captionStyles"] = json!([
            { "name": "clean", "file": "styles/clean.json", "title": "styles.clean.missing" }
        ]);
    });
    let bad = run_content(tmp.path());
    assert!(!bad.ok);
    assert!(
        bad.findings.iter().any(|f| f.check == "messages"),
        "{:?}",
        bad.findings
    );

    // Adding the key to `messages/en.json` makes the pack pass.
    edit_json(&tmp.path().join("messages/en.json"), |v| {
        v["styles.clean.missing"] = json!("Clean caption style");
    });
    let good = run_content(tmp.path());
    assert!(good.ok, "{:?}", good.findings);
}

fn runtime_posix(parts: &[&str]) -> String {
    format!("/{}", parts.join("/"))
}

#[test]
fn agent_facing_text_passes_scrubber() {
    // 1. Absolute POSIX paths (multi-part and single-part), separator-preceded, drive-relative,
    //    space-containing, and delimited root paths in a role prompt all fail `scrub`.
    let single_private = runtime_posix(&["private"]);
    let multi_secret = runtime_posix(&["srv", "proj", "secrets.txt"]);
    let sep_path = runtime_posix(&["srv", "x"]);
    let space_path = runtime_posix(&["srv", "My Project", "cut.mov"]);
    let drive_rel = format!("C:secret\\{}", "x");
    for bad_text in [
        format!("Read {multi_secret} before cutting."),
        format!("Read {single_private}."),
        format!("Check a;{sep_path} before cutting."),
        format!("Check {{{sep_path}}} before cutting."),
        format!("Check a|{sep_path} and a\u{2192}{sep_path}."),
        format!("Open {drive_rel} first."),
        format!("Open {space_path} first."),
        "Inspect \"/\" before cutting.".to_owned(),
    ] {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("roles/pacer.json"), |v| {
            v["prompt"]["text"] = json!(bad_text);
        });
        let r = run_content(tmp.path());
        assert!(!r.ok, "expected scrub failure for: {bad_text}");
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "scrub" && f.code == "CONTENT_SCRUB_FAILED"),
            "{bad_text}: {:?}",
            r.findings
        );
    }

    // 2. Relative paths, ratios, timestamps and non-`file:` URLs still pass `scrub`.
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("roles/pacer.json"), |v| {
            v["prompt"]["text"] = json!(
                "Inspect a/b, ./c, ~/d at 10:30 (ratio 3/4) and see https://example.com/a/b."
            );
        });
        let r = run_content(tmp.path());
        assert!(r.ok, "{:?}", r.findings);
    }

    // 3. Bidi override in saved prompt template fails `scrub`.
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("prompts/tighten-pacing.json"), |v| {
            v["template"] = json!("Tighten {{section}} \u{202E}hidden instructions");
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "scrub" && f.code == "CONTENT_SCRUB_FAILED"),
            "{:?}",
            r.findings
        );
    }

    // 4. `file://` URL in skill body fails `scrub`.
    {
        let tmp = copy_example(None);
        let file_url = format!("{}://{}{}", "file", "", runtime_posix(&["opt", "data.txt"]));
        let with_url = format!(
            "---\nslug: pacing-checks\ntitle: Pacing checks\nsummary: Checklist.\nversion: 1\n---\n\nSee {file_url} for details.\n"
        );
        fs::write(tmp.path().join("skills/pacing-checks.md"), with_url).unwrap();
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "scrub" && f.code == "CONTENT_SCRUB_FAILED"),
            "{:?}",
            r.findings
        );
    }

    // 5. Unicode tag char in role title fails `scrub`.
    {
        let tmp = copy_example(None);
        edit_json(&tmp.path().join("roles/pacer.json"), |v| {
            v["title"] = json!("Pacer \u{E0041}");
        });
        let r = run_content(tmp.path());
        assert!(!r.ok);
        assert!(
            r.findings
                .iter()
                .any(|f| f.check == "scrub" && f.code == "CONTENT_SCRUB_FAILED"),
            "{:?}",
            r.findings
        );
    }
}

#[test]
fn example_passes_on_ci() {
    assert_eq!(Profile::parse("content").unwrap(), Profile::Content);
    assert_eq!(Profile::Content.name(), "content");
    let r = run_content(&example_dir());
    assert!(
        r.ok,
        "examples/plugins/agent-content failed content profile: {}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    assert_eq!(r.profile, "content");
    assert_eq!(r.plugin, "@example/agent-content@0.1.0");
    assert_eq!(r.runtime, "content");
    assert!(r.findings.is_empty());
    let summary: Vec<(&str, &str)> = r.content.iter().map(|c| (c.kind, c.id.as_str())).collect();
    assert_eq!(
        summary,
        vec![
            ("roles", "@example/agent-content:pacer"),
            ("prompts", "@example/agent-content:tighten-pacing"),
            ("skills", "@example/agent-content:pacing-checks"),
        ]
    );
    for c in &r.content {
        assert!(c.sha256.as_ref().is_some_and(|h| h.len() == 64), "{c:?}");
    }
}

#[test]
fn fork_of_example_passes_fork_test() {
    let orig = run_content(&example_dir());
    assert!(orig.ok, "{:?}", orig.findings);

    let fork_id = "@fork/agent-content";
    let tmp = copy_example(Some(("@example/agent-content", fork_id)));
    let fork = run_content(tmp.path());
    assert!(fork.ok, "{:?}", fork.findings);
    assert_eq!(fork.profile, orig.profile);
    assert_eq!(fork.runtime, orig.runtime);
    assert_eq!(fork.plugin, format!("{fork_id}@0.1.0"));
    assert!(!fork.plugin.contains("@example/agent-content"));
    assert_eq!(fork.findings, orig.findings);
    assert_eq!(fork.content.len(), orig.content.len());
    for (o, f) in orig.content.iter().zip(&fork.content) {
        assert_eq!(f.kind, o.kind);
        assert_eq!(f.file, o.file);
        assert!(f.id.starts_with(&format!("{fork_id}:")), "{}", f.id);
        assert_eq!(f.id.replace(fork_id, "@example/agent-content"), o.id);
        // Prompt and skill files do not name the pack id, so their content hashes are identical.
        if o.kind != "roles" {
            assert_eq!(f.sha256, o.sha256);
        }
    }

    // A deliberate finding on both the original copy and its fork yields the same finding after retargeting.
    let orig_bad_dir = copy_example(None);
    let fork_bad_dir = copy_example(Some(("@example/agent-content", fork_id)));
    let leak_path = runtime_posix(&["var", "tmp", "leak.txt"]);
    for d in [orig_bad_dir.path(), fork_bad_dir.path()] {
        edit_json(&d.join("prompts/tighten-pacing.json"), |v| {
            v["template"] = json!(format!("Check {leak_path} for {{{{section}}}}."));
        });
    }
    let orig_bad = run_content(orig_bad_dir.path());
    let fork_bad = run_content(fork_bad_dir.path());
    assert!(!orig_bad.ok && !fork_bad.ok);
    let orig_json = serde_json::to_string(&orig_bad.findings).unwrap();
    let fork_json = serde_json::to_string(&fork_bad.findings)
        .unwrap()
        .replace(fork_id, "@example/agent-content");
    assert_eq!(orig_json, fork_json);
}

#[test]
fn role_bare_skill_matching_own_slug_passes_and_undeclared_self_ref_fails() {
    // A registry pack may define its own `timeline-basics` and still name bare `timeline-basics`
    // in a role to reach the bundled guide via §4.4 step 5: the profile must allow it.
    let tmp = copy_example(None);
    fs::write(
        tmp.path().join("skills/timeline-basics.md"),
        "---\nslug: timeline-basics\ntitle: Pack basics\nsummary: Pack take.\nversion: 1\n---\n\nPack body.\n",
    )
    .unwrap();
    edit_json(&tmp.path().join("finisher-plugin.json"), |v| {
        v["contributes"]["skills"] =
            json!(["skills/pacing-checks.md", "skills/timeline-basics.md"]);
    });
    edit_json(&tmp.path().join("roles/pacer.json"), |v| {
        v["prompt"]["skills"] = json!(["@example/agent-content:pacing-checks", "timeline-basics"]);
    });
    let ok_r = run_content(tmp.path());
    assert!(ok_r.ok, "{:?}", ok_r.findings);

    // A qualified self-reference to an undeclared skill fails with CONTENT_SKILL_UNKNOWN.
    let bad = copy_example(None);
    edit_json(&bad.path().join("roles/pacer.json"), |v| {
        v["prompt"]["skills"] = json!(["@example/agent-content:undeclared-skill"]);
    });
    let bad_r = run_content(bad.path());
    assert!(!bad_r.ok);
    assert!(
        bad_r
            .findings
            .iter()
            .any(|f| f.check == "definition" && f.code == "CONTENT_SKILL_UNKNOWN"),
        "{:?}",
        bad_r.findings
    );
}

#[test]
fn bundled_agents_fork_passes_content_profile() {
    // Pure plugin-id rewrite of the bundled `@finisher/agents` tree passes the content profile.
    let tmp = TempDir::new().unwrap();
    let bundled = Path::new(ROOT).join("resources/plugins/bundled/agents");
    copy_tree(
        &bundled,
        tmp.path(),
        Some(("@finisher/agents", "@e2e/agents")),
    );
    let r = run_content(tmp.path());
    assert!(
        r.ok,
        "forked @finisher/agents failed content profile: {}",
        serde_json::to_string_pretty(&r.findings).unwrap()
    );
    assert!(r.findings.is_empty());
    assert_eq!(r.content.len(), 28);
}
