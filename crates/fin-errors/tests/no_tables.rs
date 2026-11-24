//! One list of error codes (#323 Task 2): `fin` and the console read the catalogue, so no hand
//! table of classes is left beside it. The old tables are gone, and no source file of `fin`, the
//! server or a package (`packages/*/src`) outside its tests holds a class table: a list of three
//! or more catalogue codes bound to a name with a class in it (`USAGE_CODES`, `AGENT_DENIED`,
//! `FIN_ERROR_CODES`, …), or a match arm of three or more codes that answers an exit or a class
//! (`"A" | "B" | "C" => 7`, on one line or wrapped). A set that picks codes for a behaviour
//! (which job outcomes retry, which reads rescan) is not a class table and stays. Not scanned:
//! object maps and maps of pairs (`{ CODE: 7 }`, `new Map([["A", 7]])`; the contracts' two,
//! `DEVICE_ERROR_CODES` and `JOB_ERROR_CODES`, are pinned to the catalogue by their own tests),
//! TypeScript `switch` cases, and predicates (`matches!(c, "A" | "B" | "C")`). The guard is for
//! the shapes the deleted tables had: named lists and their union.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use fin_errors::entries;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_test(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    name.ends_with("_tests.rs")
        || name == "tests.rs"
        || name.contains(".test.")
        || path
            .components()
            .any(|c| matches!(c.as_os_str().to_str(), Some("test" | "tests" | "generated")))
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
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

/// The class names, as a word of an identifier or an arm's answer.
const CLASSES: [&str; 7] = [
    "DENIED",
    "PENDING",
    "USAGE",
    "CONFLICT",
    "UNAVAILABLE",
    "VALIDATION",
    "INTERNAL",
];

/// Whether `name` is a class table's: one of its `_`-separated words (any case) is a class name
/// or `RESULT` (`JOB_RESULT_CODES`), or it is the union of them all (`FIN_ERROR_CODES`,
/// `ERROR_CODES`, `ALL_CODES`, any case).
fn class_table(name: &str) -> bool {
    let upper = snake_upper(name);
    upper
        .split('_')
        .any(|w| CLASSES.contains(&w) || w == "RESULT")
        || matches!(
            upper.as_str(),
            "FIN_ERROR_CODES" | "ERROR_CODES" | "ALL_CODES"
        )
}

/// `deniedCodes` → `DENIED_CODES`; `AGENT_DENIED` stays.
fn snake_upper(name: &str) -> String {
    let mut out = String::new();
    let mut prev = '_';
    for c in name.chars() {
        if c.is_ascii_uppercase() && prev.is_ascii_lowercase() {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
        prev = c;
    }
    out
}

/// Whether a match arm's answer (the text after `=>`) is an exit or a class: a number 2–8, a
/// class name (`DENIED`, `Class::Denied`, `"denied"`) or `EXIT.<class>`.
fn class_answer(answer: &str) -> bool {
    let word: String = answer
        .trim_start_matches(|c: char| c.is_whitespace() || c == '{')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '.' | '"'))
        .collect();
    let last = word
        .rsplit([':', '.'])
        .next()
        .unwrap_or("")
        .trim_matches('"');
    matches!(last, "2" | "3" | "4" | "5" | "6" | "7" | "8")
        || CLASSES.contains(&last.to_ascii_uppercase().as_str())
}

/// The 1-based lines of match arms in `text` that list three or more distinct catalogue codes
/// (`"A" | "B" | "C" =>`) and answer an exit or a class.
fn arms(text: &str, codes: &BTreeSet<&str>) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("=>") {
        let arrow = from + at;
        let start = text[..arrow]
            .rfind([',', '{', '}', ';'])
            .map_or(0, |i| i + 1);
        let arm = &text[start..arrow];
        let named: BTreeSet<&str> = arm
            .split('|')
            .map(|p| p.trim().trim_matches('"'))
            .filter(|p| codes.contains(p))
            .collect();
        if named.len() >= 3 && class_answer(&text[arrow + 2..]) {
            found.push(text[..arrow].lines().count().max(1));
        }
        from = arrow + 2;
    }
    found
}

/// The name a list starting at `before.len()` is bound to: the last `const`/`let`/`static`
/// binding of the statement it is in (`const T: &[&str] = &[`, `const T = new Set([`).
fn bound_name(before: &str) -> Option<&str> {
    let stmt = &before[before.rfind([';', '}']).map_or(0, |i| i + 1)..];
    let rest = ["const ", "let ", "static "]
        .iter()
        .filter_map(|k| stmt.rfind(k).map(|i| &stmt[i + k.len()..]))
        .min_by_key(|r| r.len())?;
    let rest = rest.trim_start_matches("mut ").trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

/// The 1-based lines where a `[ … ]` of `text` bound to a class table's name holds three or
/// more distinct catalogue codes as string literals. The whole file is read: a test module inside
/// a source file binds its lists to plain names (`for (code, exit) in [`), which never match.
fn tables(text: &str, codes: &BTreeSet<&str>) -> Vec<usize> {
    let mut found = Vec::new();
    let mut rest = text;
    let mut offset = 0;
    while let Some(open) = rest.find('[') {
        let body = &rest[open + 1..];
        let Some(close) = body.find(']') else { break };
        let named: BTreeSet<&str> = body[..close]
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|s| codes.contains(s))
            .collect();
        if named.len() >= 3 && bound_name(&text[..offset + open]).is_some_and(class_table) {
            found.push(text[..offset + open].lines().count().max(1));
        }
        offset += open + 1;
        rest = body;
    }
    found
}

#[test]
fn no_code_tables_outside_fin_errors() {
    let root = repo();
    for gone in [
        "crates/fin/src/output_codes.rs",
        "crates/fin/src/output_codes_agent.rs",
        "crates/fin/src/output_codes_media.rs",
        "crates/fin/src/output_codes_analysis.rs",
        "apps/finisherd/src/console/exit-codes.ts",
    ] {
        assert!(
            !root.join(gone).exists(),
            "{gone}: the catalogue is the one list"
        );
    }
    let codes: BTreeSet<&str> = entries().map(|e| e.code).collect();
    let mut files = Vec::new();
    sources(&root.join("crates/fin/src"), &mut files);
    sources(&root.join("apps/finisherd/src"), &mut files);
    for package in std::fs::read_dir(root.join("packages")).unwrap() {
        let src = package.unwrap().path().join("src");
        if src.is_dir() {
            sources(&src, &mut files);
        }
    }
    assert!(files.len() > 100, "found {} sources", files.len());
    let mut offending = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for line in tables(&text, &codes).into_iter().chain(arms(&text, &codes)) {
            offending.push(format!(
                "{}:{line}",
                file.strip_prefix(&root).unwrap().display()
            ));
        }
    }
    assert!(
        offending.is_empty(),
        "lists of catalogue codes (a row in crates/fin-errors/src/codes/ instead): {offending:#?}"
    );
}

#[test]
fn the_scan_finds_a_class_table() {
    let codes: BTreeSet<&str> = ["A_ONE", "B_TWO", "C_THREE"].into();
    let three = "\"A_ONE\", \"B_TWO\",\n \"C_THREE\"";
    let rust = format!(
        "x\nconst AGENT_USAGE_CODES: &[&str] = &[{three}];\nlet y = [\"A_ONE\", \"B_TWO\"];"
    );
    assert_eq!(tables(&rust, &codes), vec![2]);
    let ts = format!("export const FIN_ERROR_CODES: ReadonlySet<string> = new Set([{three}]);");
    assert_eq!(tables(&ts, &codes), vec![1]);
    let behaviour = format!("const TRANSIENT_EXITS = new Set([{three}]);");
    assert_eq!(tables(&behaviour, &codes), Vec::<usize>::new());
    // A `#[cfg(test)]` item early in a file hides nothing after it (review of #323 Task 2).
    let late = format!(
        "#[cfg(test)]\nuse x;\nfn a() {{}}\nconst AGENT_DENIED_CODES: &[&str] = &[{three}];"
    );
    assert_eq!(tables(&late, &codes), vec![4]);
    let plain = format!("const DENIED = new Set([{three}]);\nconst deniedCodes = [{three}];");
    assert_eq!(tables(&plain, &codes), vec![1, 3]);
    let in_test = format!(
        "#[cfg(test)]\nmod tests {{\n    fn t() {{ for (code, exit) in [{three}] {{}} }}\n}}"
    );
    assert_eq!(tables(&in_test, &codes), Vec::<usize>::new());
}

#[test]
fn the_scan_finds_a_class_arm() {
    let codes: BTreeSet<&str> = ["A_ONE", "B_TWO", "C_THREE"].into();
    let rust = "match c {\n    \"A_ONE\" | \"B_TWO\" | \"C_THREE\" => 7,\n    _ => 6,\n}";
    assert_eq!(arms(rust, &codes), vec![2]);
    let class = "match c { \"A_ONE\" | \"B_TWO\" | \"C_THREE\" => Class::Denied, _ => x }";
    assert_eq!(arms(class, &codes), vec![1]);
    let behaviour = "match c { \"A_ONE\" | \"B_TWO\" | \"C_THREE\" => true, _ => false }";
    assert_eq!(arms(behaviour, &codes), Vec::<usize>::new());
    let wrapped = "match c {\n    \"A_ONE\"\n    | \"B_TWO\"\n    | \"C_THREE\" => {\n        CONFLICT\n    }\n    _ => 6,\n}";
    assert_eq!(arms(wrapped, &codes), vec![4]);
    let two = "match c { \"A_ONE\" | \"B_TWO\" => 7, _ => 6 }";
    assert_eq!(arms(two, &codes), Vec::<usize>::new());
}
