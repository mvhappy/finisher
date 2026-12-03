//! Token-checked command metadata (8J Task 13, fc §3.14, §6.3 M2): a command's argument property
//! names are tokens (`[A-Za-z][A-Za-z0-9_]{0,63}`) at every nesting level; its `title` and every
//! argument `description` are message keys of the lower-case grammar
//! `[a-z0-9][a-z0-9._-]{0,127}`; their `en` texts hold no control, bidi, line-separator or tag
//! character, a title is at most 120 characters and a description at most 1 KiB. What `fin help`
//! prints and what an agent's tool description says is therefore a token, never a terminal
//! sequence or a hidden instruction.

use crate::support;

use fin_plugin_api::{Invalid, Manifest, PackageFiles, SourceClass, validate};
use serde_json::{Value, json};
use support::{MemFiles, check_with, ctx, fixture, reasons, set};

fn command(args: Value) -> Value {
    json!({ "name": "tidy", "title": "cmd.tidy", "args": args })
}

fn plugin(commands: Value) -> Value {
    let v = set(
        fixture("code-node"),
        "/contributes",
        json!({ "commands": commands }),
    );
    let v = set(v, "/messages", json!("i18n"));
    let v = set(v, "/locales", json!(["en"]));
    set(v, "/requires", json!(["kind:commands"]))
}

fn catalogue(en: Value) -> MemFiles {
    MemFiles::full().with("i18n/en.json", en.to_string().as_bytes())
}

fn plain() -> MemFiles {
    catalogue(json!({ "cmd.tidy": "Tidy", "cmd.tidy.count": "How many" }))
}

fn run(v: &Value, files: &MemFiles) -> Result<Manifest, Vec<Invalid>> {
    check_with(v, files, &ctx(SourceClass::Registry))
}

fn errors(v: &Value, files: &MemFiles) -> Vec<Invalid> {
    run(v, files).unwrap_err()
}

fn object(props: Value) -> Value {
    json!({ "type": "object", "properties": props, "additionalProperties": false })
}

/// Exactly one error, `PLUGIN_MANIFEST_INVALID {path, reason}`.
fn only(errs: &[Invalid], path: &str, reason: &str) {
    assert_eq!(errs.len(), 1, "{errs:?}");
    assert_eq!(errs[0].code, "PLUGIN_MANIFEST_INVALID", "{errs:?}");
    assert_eq!(errs[0].path(), Some(path), "{errs:?}");
    assert_eq!(errs[0].reason(), Some(reason), "{errs:?}");
}

#[test]
fn property_name_with_escape_refused() {
    let v = plugin(json!([command(object(
        json!({ "ok": { "type": "string" }, "a\u{1b}[31mred": { "type": "string" } })
    ))]));
    only(
        &errors(&v, &plain()),
        "/contributes/commands/0/args/properties",
        "propertyName",
    );
}

#[test]
fn property_names_are_tokens_at_every_level() {
    let nested = |inner: Value| {
        plugin(json!([command(object(json!({
            "box": object(inner.clone()),
            "list": { "type": "array", "items": object(inner) },
        })))]))
    };
    let errs = errors(
        &nested(json!({ "bad name": { "type": "string" } })),
        &plain(),
    );
    let paths: Vec<_> = errs.iter().filter_map(Invalid::path).collect();
    assert_eq!(
        paths,
        [
            "/contributes/commands/0/args/properties/box/properties",
            "/contributes/commands/0/args/properties/list/items/properties",
        ]
    );
    assert!(errs.iter().all(|e| e.reason() == Some("propertyName")));
    // The offending name is named, never interpolated raw into the message.
    assert!(errs.iter().all(|e| !e.message.contains('\u{1b}')));
}

#[test]
fn property_name_grammar() {
    let long_ok = format!("a{}", "b".repeat(63));
    for ok in ["a", "A", "sleepMs", "a_b", "A9_", long_ok.as_str()] {
        let v = plugin(json!([command(object(
            json!({ ok: { "type": "string" } })
        ))]));
        assert!(run(&v, &plain()).is_ok(), "{ok:?} was refused");
    }
    let too_long = format!("a{}", "b".repeat(64));
    for bad in [
        "",
        "9a",
        "_a",
        "a-b",
        "a b",
        "a.b",
        "é",
        "a\n",
        "a\u{202e}b",
        "a\u{e0041}",
        &too_long,
    ] {
        let v = plugin(json!([command(object(
            json!({ bad: { "type": "string" } })
        ))]));
        let errs = run(&v, &plain()).expect_err(bad);
        assert!(
            errs.iter().any(|e| e.reason() == Some("propertyName")
                && e.path() == Some("/contributes/commands/0/args/properties")),
            "{bad:?}: {errs:?}"
        );
    }
}

#[test]
fn title_with_bidi_refused() {
    let v = plugin(json!([command(object(json!({})))]));
    for bad in [
        "Tidy \u{202e}up",
        "Tidy \u{2066}up",
        "Tidy \u{200f}up",
        "Tidy \u{61c}up",
    ] {
        let files = catalogue(json!({ "cmd.tidy": bad }));
        only(
            &errors(&v, &files),
            "/contributes/commands/0/title",
            "textChars",
        );
    }
}

#[test]
fn text_with_control_separator_or_tag_characters_refused() {
    let v = plugin(json!([command(object(
        json!({ "count": { "type": "integer", "description": "cmd.tidy.count" } })
    ))]));
    for bad in [
        "a\u{1b}[2Jb",
        "a\nb",
        "a\tb",
        "a\u{7f}b",
        "a\u{85}b",
        "a\u{2028}b",
        "a\u{2029}b",
        // A tag character spells hidden ASCII an agent can read and a person cannot.
        "a\u{e0049}\u{e0067}b",
    ] {
        let files = catalogue(json!({ "cmd.tidy": "Tidy", "cmd.tidy.count": bad }));
        only(
            &errors(&v, &files),
            "/contributes/commands/0/args/properties/count/description",
            "textChars",
        );
        let files = catalogue(json!({ "cmd.tidy": bad, "cmd.tidy.count": "How many" }));
        only(
            &errors(&v, &files),
            "/contributes/commands/0/title",
            "textChars",
        );
    }
    // Ordinary text in any script, emoji and punctuation stays.
    let files = catalogue(json!({ "cmd.tidy": "Aufräumen ✂️ 日本語 «x»", "cmd.tidy.count": "n" }));
    assert!(run(&v, &files).is_ok());
}

#[test]
fn format_characters_are_refused_but_joiners_stay() {
    let v = plugin(json!([command(object(json!({})))]));
    // Unicode category Cf (M2's `CONTROL_CHARS`), any block, bar ZWNJ and ZWJ.
    for bad in [
        "a\u{fff9}b",
        "a\u{200b}b",
        "a\u{feff}b",
        "a\u{ad}b",
        "a\u{2060}b",
        "a\u{206a}b",
        "a\u{600}b",
        "a\u{180e}b",
        "a\u{1d173}b",
        "a\u{e0001}b",
    ] {
        let files = catalogue(json!({ "cmd.tidy": bad }));
        only(
            &errors(&v, &files),
            "/contributes/commands/0/title",
            "textChars",
        );
    }
    let files = catalogue(json!({ "cmd.tidy": "می\u{200c}خواهم \u{1f468}\u{200d}\u{1f469}" }));
    assert!(run(&v, &files).is_ok());
}

#[test]
fn refused_property_names_never_reach_a_path() {
    let esc = "\u{1b}[31mx";
    // A description key of the broad grammar the lower-case rule refuses, a missing one and a
    // too long text, all under a refused name: one `propertyName` error, no path with the name.
    for (key, en) in [
        (
            "cmd.badKey",
            json!({ "cmd.tidy": "Tidy", "cmd.badKey": "n" }),
        ),
        ("cmd.gone", json!({ "cmd.tidy": "Tidy" })),
        (
            "cmd.long",
            json!({ "cmd.tidy": "Tidy", "cmd.long": "x".repeat(2000) }),
        ),
        (
            "cmd.ctl",
            json!({ "cmd.tidy": "Tidy", "cmd.ctl": "a\u{1b}b" }),
        ),
    ] {
        let v = plugin(json!([command(object(
            json!({ esc: { "type": "string", "description": key } })
        ))]));
        let errs = errors(&v, &catalogue(en));
        only(
            &errs,
            "/contributes/commands/0/args/properties",
            "propertyName",
        );
    }
}

#[test]
fn title_and_description_lengths() {
    let v = plugin(json!([command(object(
        json!({ "count": { "type": "integer", "description": "cmd.tidy.count" } })
    ))]));
    let at =
        |title: &str, desc: &str| catalogue(json!({ "cmd.tidy": title, "cmd.tidy.count": desc }));
    // 120 characters (not bytes) and 1 KiB.
    assert!(run(&v, &at(&"é".repeat(120), &"x".repeat(1024))).is_ok());
    only(
        &errors(&v, &at(&"é".repeat(121), "n")),
        "/contributes/commands/0/title",
        "titleLength",
    );
    only(
        &errors(&v, &at("Tidy", &"x".repeat(1025))),
        "/contributes/commands/0/args/properties/count/description",
        "descriptionLength",
    );
}

#[test]
fn message_keys_use_the_lower_case_grammar() {
    let upper = plugin(json!([json!({
        "name": "tidy", "title": "cmd.tidyUp", "args": object(json!({})),
    })]));
    let files = catalogue(json!({ "cmd.tidyUp": "Tidy" }));
    only(
        &errors(&upper, &files),
        "/contributes/commands/0/title",
        "textKey",
    );
    let desc = plugin(json!([command(object(
        json!({ "count": { "type": "integer", "description": "cmd.howMany" } })
    ))]));
    let files = catalogue(json!({ "cmd.tidy": "Tidy", "cmd.howMany": "n" }));
    only(
        &errors(&desc, &files),
        "/contributes/commands/0/args/properties/count/description",
        "textKey",
    );
    // A key the catalogue lacks is `messageKeyMissing`, reported once, not as a text problem.
    let files = catalogue(json!({ "cmd.tidy": "Tidy" }));
    assert_eq!(
        reasons(run(
            &plugin(json!([command(object(
                json!({ "count": { "type": "integer", "description": "cmd.tidy.count" } })
            ))])),
            &files
        )),
        ["messageKeyMissing"]
    );
}

#[test]
fn other_locales_are_not_token_checked() {
    // Only `en` is the text an agent reads; other catalogues are the person's.
    let v = set(
        plugin(json!([command(object(json!({})))])),
        "/locales",
        json!(["en", "de"]),
    );
    let files = plain().with(
        "i18n/de.json",
        json!({ "cmd.tidy": "Aufr\u{202e}äumen" })
            .to_string()
            .as_bytes(),
    );
    assert!(run(&v, &files).is_ok());
}

/// A package folder on disk; `.1` are the executables the build places later, and `dist/` (a
/// code example's bundle) is taken as built.
struct DirFiles(std::path::PathBuf, Vec<String>);

impl PackageFiles for DirFiles {
    fn exists(&self, path: &str) -> bool {
        self.1.iter().any(|e| e == path) || path.starts_with("dist/") || self.0.join(path).is_file()
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        match std::fs::read(self.0.join(path)) {
            Err(_) if path.starts_with("dist/") => Some(b"export {}".to_vec()),
            r => r.ok(),
        }
    }
}

/// The message keys of `schema`'s descriptions, any depth.
fn descriptions(schema: &Value, out: &mut Vec<String>) {
    if let Some(d) = schema.get("description").and_then(Value::as_str) {
        out.push(d.to_string());
    }
    for child in schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|o| o.values())
    {
        descriptions(child, out);
    }
    if let Some(items) = schema.get("items") {
        descriptions(items, out);
    }
}

fn token_key(k: &str) -> bool {
    let b = k.as_bytes();
    !b.is_empty()
        && b.len() <= 128
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter().all(|&c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

#[test]
fn examples_and_bundled_still_valid() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut commands = 0;
    for (parent, source) in [
        ("examples/plugins", SourceClass::Registry),
        ("resources/plugins/bundled", SourceClass::Bundled),
    ] {
        for entry in std::fs::read_dir(repo.join(parent)).unwrap() {
            let dir = entry.unwrap().path();
            let Ok(bytes) = std::fs::read(dir.join("finisher-plugin.json")) else {
                continue;
            };
            let manifest: Manifest = serde_json::from_slice(&bytes).unwrap();
            let files = DirFiles(dir.clone(), manifest.executables());
            validate(&bytes, &files, &ctx(source))
                .unwrap_or_else(|e| panic!("{} does not validate: {e:?}", dir.display()));
            // The grammar, checked here on its own terms, so the folders cannot drift from it.
            for c in &manifest.contributes.commands {
                commands += 1;
                let mut keys = vec![c.title.clone()];
                descriptions(c.args.as_value(), &mut keys);
                for k in keys {
                    assert!(token_key(&k), "{}: {k:?}", dir.display());
                }
            }
        }
    }
    assert!(commands >= 2, "the examples' commands were not seen");
}
