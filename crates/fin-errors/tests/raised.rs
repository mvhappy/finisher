//! Every code raised has a row (#100, #669): the error and warning codes the non-test sources of
//! the crates, the server and the packages raise are all in the catalogue, so a new raise site
//! cannot fall back to `internal` (exit 6) unseen. A code-shaped literal (`^[A-Z][A-Z0-9_]+$`) is
//! taken for a raised code:
//! - in any raise form: the first argument of a call to a name ending in `Error`, `Failure` or
//!   `error`, or to `finErrorRaw` or `warn` (`CoreError::new("X"`, `finError("X"`,
//!   `warn(warnings, "X"`), or the value of a `code` key (`code: "X"`, `"code": "X"`);
//! - with an underscore, wherever a value is chosen or handed on: any argument of a call
//!   (`refuse(path, "X")`, `Invalid::new("X"`), a `=>` result, `return`, a ternary's branch or
//!   `??`, a block's tail (`if … { "X" } else { "Y" }`), a binding or an assignment
//!   (`const X: &str = "X"`, `let code = …`).
//!
//! An environment variable read (`var("FIN_X")`, `env!(…)`) and a prefix (`"GPU_"`) are skipped.
//! A literal that is no code where it stands (an env var's name, a reason in `details`, a name
//! table's name) is listed in `tests/data/not_codes.txt` with its file and the reason, and holds
//! in that file only.
//!
//! Not seen here, so left to strict mode in tests (`FIN_STRICT_ERRORS`, `fin`'s `finish()`): a
//! code built at run time (`format!`, a template, a code relayed from a worker, a plugin or the
//! OS), one in an array or an object value other than `code`'s (a table of codes), one after
//! `||`, and one whose call is not balanced in its brackets before it. Not scanned: tools with
//! their own error vocabulary that never reach Finisher's wire (`fin-plugin` and its registry
//! editor, the plugin test harness, the eval runner).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use fin_errors::entries;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Tools with their own error vocabulary (see the module comment).
const OWN_VOCABULARY: [&str; 4] = [
    "crates/fin-plugin-cli/",
    "crates/fin-plugin-test/",
    "crates/fin-registry/src/editor/",
    "packages/eval/",
];

fn is_test(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with("_tests.rs")
        || name == "tests.rs"
        || name.contains(".test.")
        || path.components().any(|c| {
            matches!(
                c.as_os_str().to_str(),
                Some("test" | "tests" | "generated" | "benches" | "examples")
            )
        })
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n == "node_modules") {
                continue;
            }
            sources(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "ts" | "mts" | "tsx" | "js" | "mjs")
        ) && !is_test(&path)
        {
            out.push(path);
        }
    }
}

/// `text` with each `#[cfg(test)]` item that is an inline module (`mod x { … }`) blanked out,
/// its newlines kept so line numbers hold.
fn without_test_modules(text: &str) -> String {
    let mut out = text.to_string();
    let mut from = 0;
    while let Some(at) = out[from..].find("#[cfg(test)]") {
        let start = from + at;
        let rest = &out[start + "#[cfg(test)]".len()..];
        let item = rest.trim_start();
        let is_mod = item.starts_with("mod ") || item.starts_with("pub mod ");
        let open = item.find(['{', ';']).filter(|_| is_mod);
        let Some(open) = open.filter(|&i| item.as_bytes()[i] == b'{') else {
            from = start + 1;
            continue;
        };
        let body_start = start + "#[cfg(test)]".len() + (rest.len() - item.len()) + open;
        let mut depth = 0usize;
        let mut end = out.len();
        for (i, c) in out[body_start..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = body_start + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        // Byte for byte, so the offsets after it hold.
        let blank: String = out[start..end]
            .chars()
            .map(|c| {
                if c == '\n' {
                    "\n".to_string()
                } else {
                    " ".repeat(c.len_utf8())
                }
            })
            .collect();
        out.replace_range(start..end, &blank);
        from = end;
    }
    out
}

fn is_code(s: &str) -> bool {
    let mut chars = s.chars();
    s.len() >= 3
        && chars.next().is_some_and(|c| c.is_ascii_uppercase())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

fn ident_before(s: &str) -> &str {
    let start = s
        .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    &s[start..]
}

/// Whether the text before a string literal (`before`) makes it a raised code.
fn raise_head(before: &str) -> bool {
    let b = before.trim_end();
    if let Some(key) = b.strip_suffix(':') {
        let key = key.trim_end();
        return key.ends_with("\"code\"") || ident_before(key) == "code";
    }
    let b = match b.strip_suffix(',') {
        // `warn(warnings, "X"`: the code is the second argument.
        Some(arg) => {
            let arg = arg.trim_end();
            let name = ident_before(arg);
            match arg[..arg.len() - name.len()].trim_end().strip_suffix('(') {
                Some(call) if !name.is_empty() && ident_before(call.trim_end()) == "warn" => {
                    return true;
                }
                _ => return false,
            }
        }
        None => b,
    };
    let Some(call) = b.strip_suffix('(') else {
        return false;
    };
    let call = call.trim_end();
    let call = call.strip_suffix("::new").unwrap_or(call);
    let name = ident_before(call);
    name.ends_with("Error")
        || name.ends_with("Failure")
        || name.ends_with("error")
        || name == "finErrorRaw"
        || name == "warn"
}

/// The opener (`(`, `[` or `{`) of the innermost bracket `before` leaves open, if any (brackets
/// inside strings are not told apart; they are mostly balanced).
fn enclosing(before: &str) -> Option<char> {
    let mut depth = 0usize;
    for c in before.chars().rev().take(4000) {
        match c {
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' if depth == 0 => return Some(c),
            '(' | '[' | '{' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Calls whose argument is an environment variable's name (`std::env::var("FIN_X")`, `env!(…)`).
const ENV_READS: [&str; 9] = [
    "var",
    "var_os",
    "env",
    "env_path",
    "env_flag",
    "env_remove",
    "remove_var",
    "set_var",
    "test_hook",
];

/// Whether a code-shaped literal sits where a value is chosen or handed on (`before` the text up
/// to it, `after` the text after it): an argument of a call; a match arm's or an arrow
/// function's result (`=>`); `return`; either branch of a ternary (`?`, `:`) or `??`; the tail of
/// a block (`{ "X" }`, `else { "X" }`); the value of a binding or an assignment
/// (`const X: &str = "X"`, `let code = …`, `e.code = "X"`). Not: an array element, an object
/// value other than `code`'s, a comparison, a match pattern.
fn value_position(before: &str, after: &str) -> bool {
    let b = before.trim_end();
    if b.ends_with("=>") || b.ends_with("??") || b.ends_with('?') {
        return true;
    }
    if ident_before(b) == "return" {
        return true;
    }
    if b.ends_with('{') {
        return after.trim_start().starts_with('}');
    }
    if let Some(call) = b.strip_suffix('(') {
        // An environment variable read is never a code.
        let call = call.trim_end();
        let call = call.strip_suffix('!').unwrap_or(call);
        return !ENV_READS.contains(&ident_before(call));
    }
    if b.ends_with(',') {
        return enclosing(b) == Some('(');
    }
    if let Some(lhs) = b.strip_suffix('=') {
        return !lhs.ends_with(['=', '!', '<', '>']);
    }
    if let Some(head) = b.strip_suffix(':') {
        // A ternary's else branch: a `?` since the expression began.
        let start = head.rfind([',', ';', '{', '(', '[']).map_or(0, |i| i + 1);
        return head[start..].contains(" ? ");
    }
    false
}

/// Each code `text` raises in a scanned form, with its 1-based line: any code-shaped literal in a
/// raise form ([`raise_head`]), and one with an underscore where a value is chosen or handed on
/// ([`value_position`]).
fn raised(text: &str) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find('"') {
        let open = from + at;
        let Some(len) = text[open + 1..].find('"') else {
            break;
        };
        let lit = &text[open + 1..open + 1 + len];
        if is_code(lit) {
            let before = &text[..open];
            let after = &text[open + len + 2..];
            // A literal ending in `_` is a prefix (`starts_with("GPU_")`), never a whole code.
            let wide = lit.contains('_') && !lit.ends_with('_') && value_position(before, after);
            if raise_head(before) || wide {
                out.push((lit.to_string(), before.lines().count().max(1)));
            }
        }
        from = open + 1;
    }
    out
}

/// `tests/data/not_codes.txt`: `CODE<TAB>path<TAB>reason` lines, sorted, each pair once. An
/// exemption holds in its own file only, so a literal that is no code there cannot hide the same
/// code raised elsewhere.
fn not_codes() -> BTreeMap<(String, String), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/not_codes.txt");
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = BTreeMap::new();
    let mut last = (String::new(), String::new());
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.splitn(3, '\t');
        let (Some(code), Some(file), Some(why)) = (parts.next(), parts.next(), parts.next()) else {
            panic!("not CODE<TAB>path<TAB>reason: {line:?}");
        };
        let key = (code.to_string(), file.to_string());
        assert!(
            key > last,
            "not_codes.txt is not sorted or repeats {code} in {file}"
        );
        assert!(!why.trim().is_empty(), "{code} in {file}: no reason");
        last = key.clone();
        out.insert(key, why.to_string());
    }
    out
}

#[test]
fn every_raised_code_has_a_row() {
    let root = repo();
    let mut files = Vec::new();
    for top in ["crates", "packages"] {
        for dir in std::fs::read_dir(root.join(top)).unwrap() {
            sources(&dir.unwrap().path().join("src"), &mut files);
        }
    }
    sources(&root.join("apps/finisherd/src"), &mut files);
    files.retain(|f| {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        !OWN_VOCABULARY.iter().any(|p| rel.starts_with(p))
    });
    assert!(files.len() > 1000, "found {} sources", files.len());

    let rows: BTreeSet<&str> = entries().map(|e| e.code).collect();
    let exempt = not_codes();
    let mut missing: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut seen_exempt = BTreeSet::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let text = if file.extension().is_some_and(|e| e == "rs") {
            without_test_modules(&text)
        } else {
            text
        };
        let rel = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        for (code, line) in raised(&text) {
            if rows.contains(code.as_str()) {
                continue;
            }
            let key = (code, rel.clone());
            if exempt.contains_key(&key) {
                seen_exempt.insert(key);
                continue;
            }
            let (code, _) = key;
            missing
                .entry(code)
                .or_default()
                .push(format!("{rel}:{line}"));
        }
    }
    assert!(
        missing.is_empty(),
        "raised codes with no row in crates/fin-errors/src/codes/ (add a row; or, for a literal no \
         client sees as a code, a line in tests/data/not_codes.txt): {missing:#?}"
    );
    for key @ (code, file) in exempt.keys() {
        assert!(
            !rows.contains(code.as_str()),
            "not_codes.txt lists {code}, which has a row: delete the line"
        );
        assert!(
            seen_exempt.contains(key),
            "not_codes.txt lists {code} in {file}, which no longer holds it in a scanned form: delete the line"
        );
    }
}

#[test]
fn the_scan_finds_the_raise_forms() {
    let found = |t: &str| -> Vec<String> { raised(t).into_iter().map(|(c, _)| c).collect() };
    assert_eq!(found(r#"CoreError::new("A_ONE", "m")"#), ["A_ONE"]);
    assert_eq!(found("JobError::new(\n    \"A_ONE\",\n m)"), ["A_ONE"]);
    assert_eq!(found(r#"throw finError("A_ONE", "m", {})"#), ["A_ONE"]);
    assert_eq!(found(r#"finErrorRaw("A_ONE", "m")"#), ["A_ONE"]);
    assert_eq!(found(r#"new CatalogFailure("A_ONE", "m")"#), ["A_ONE"]);
    assert_eq!(
        found(r#"new FinError({ code: "A_ONE", message })"#),
        ["A_ONE"]
    );
    assert_eq!(
        found(r#"json!({ "code": "A_ONE", "message": m })"#),
        ["A_ONE"]
    );
    assert_eq!(
        found(r#"Warning { code: "A_ONE".into(), message }"#),
        ["A_ONE"]
    );
    assert_eq!(
        found(r#"warn("A_ONE", m); warn(w, "B_TWO", 3)"#),
        ["A_ONE", "B_TWO"]
    );
    // Not raised: a reason, an env var, a comparison.
    let none = Vec::<String>::new();
    assert_eq!(found(r#"{ reason: "A_ONE" }"#), none);
    assert_eq!(found(r#"std::env::var("FIN_X")"#), none);
    assert_eq!(found(r#"env!("CARGO_PKG_VERSION")"#), none);
    assert_eq!(found(r#"e.code === "A_ONE""#), none);
}

/// The review's misses (#100): a code as a later argument, a binding, a branch of a choice.
#[test]
fn the_scan_finds_a_code_wherever_a_value_is_chosen() {
    let found = |t: &str| -> Vec<String> { raised(t).into_iter().map(|(c, _)| c).collect() };
    let none = Vec::<String>::new();
    // Any argument of a call (`refuse(path, "PRIVATE_FILE_UNSAFE")`, `Invalid::new(`).
    assert_eq!(found(r#"refuse(path, "A_ONE", m)"#), ["A_ONE"]);
    assert_eq!(found("Invalid::new(\n  \"A_ONE\",\n  m)"), ["A_ONE"]);
    assert_eq!(found(r#"f(g(x), "A_ONE")"#), ["A_ONE"]);
    // `let code = if … { "A" } else { "B" }` (`INVALID_SID`), a match arm, `return`.
    assert_eq!(
        found(r#"let code = if bad { "A_ONE" } else { "B_TWO" };"#),
        ["A_ONE", "B_TWO"]
    );
    assert_eq!(
        found(r#"match k { K::A => "A_ONE", _ => "B_TWO" }"#),
        ["A_ONE", "B_TWO"]
    );
    assert_eq!(found(r#"return "A_ONE";"#), ["A_ONE"]);
    // A ternary's branches, `??`, a binding, an assignment.
    assert_eq!(
        found(r#"const c = ok ? "A_ONE" : "B_TWO";"#),
        ["A_ONE", "B_TWO"]
    );
    assert_eq!(found(r#"x ?? "A_ONE""#), ["A_ONE"]);
    assert_eq!(found(r#"const CANCELLED: &str = "A_ONE";"#), ["A_ONE"]);
    assert_eq!(found(r#"e.code = "A_ONE";"#), ["A_ONE"]);
    // Not: no underscore, a prefix, an array element, an object value, a match pattern, a
    // comparison.
    assert_eq!(found(r#"return "TIMEOUT";"#), none);
    assert_eq!(found(r#"s.starts_with("GPU_")"#), none);
    assert_eq!(found(r#"const T = ["A_ONE", "B_TWO"];"#), none);
    assert_eq!(found(r#"{ reason: "A_ONE", at: "B_TWO" }"#), none);
    assert_eq!(found(r#"match c { "A_ONE" | "B_TWO" => 1, _ => 2 }"#), none);
    assert_eq!(found(r#"if (c === "A_ONE" || c != "B_TWO") {}"#), none);
    // The line of each.
    assert_eq!(raised("a\n\nfinError(\"A_ONE\")"), [("A_ONE".into(), 3)]);
}

#[test]
fn test_modules_are_not_scanned() {
    let src = "fn a() { CoreError::new(\"A_ONE\", m) }\n#[cfg(test)]\nmod tests {\n    fn t() { CoreError::new(\"B_TWO\", m); if x { y } }\n}\nfn b() { CoreError::new(\"C_THREE\", m) }\n";
    let kept = without_test_modules(src);
    let codes: Vec<(String, usize)> = raised(&kept);
    assert_eq!(codes, [("A_ONE".into(), 1), ("C_THREE".into(), 6)]);
    // A `#[cfg(test)]` on anything but an inline module is left alone.
    let item = "#[cfg(test)]\nuse x;\nfn b() { CoreError::new(\"C_THREE\", m) }";
    assert_eq!(without_test_modules(item), item);
}
