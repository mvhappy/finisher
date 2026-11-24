//! One list of error codes (#323 Task 2): `fin` and the console read the catalogue, so no hand
//! table of classes is left beside it. The old tables are gone, and no source file of `fin` or the
//! server binds a list of three or more catalogue codes to a class table's name (`USAGE_CODES`,
//! `AGENT_DENIED_CODES`, `FIN_ERROR_CODES`, …) outside its tests. A set that picks codes for a
//! behaviour (which job outcomes retry, which reads rescan) is not a class table and stays.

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
            .any(|c| matches!(c.as_os_str().to_str(), Some("test" | "tests")))
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("rs" | "ts" | "mts")
        ) && !is_test(&path)
        {
            out.push(path);
        }
    }
}

/// Whether `name` is a class table's: `<CLASS>_CODES` with any prefix, `JOB_RESULT_CODES`, or the
/// union of them all (`FIN_ERROR_CODES`, `ERROR_CODES`, `ALL_CODES`).
fn class_table(name: &str) -> bool {
    const CLASSES: [&str; 8] = [
        "DENIED",
        "PENDING",
        "USAGE",
        "CONFLICT",
        "UNAVAILABLE",
        "VALIDATION",
        "INTERNAL",
        "RESULT",
    ];
    let Some(head) = name.strip_suffix("_CODES") else {
        return false;
    };
    CLASSES
        .iter()
        .any(|c| head == *c || head.ends_with(&format!("_{c}")))
        || matches!(head, "FIN_ERROR" | "ERROR" | "ALL")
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
/// more distinct catalogue codes as string literals. A Rust file's `#[cfg(test)]` part is a test.
fn tables(text: &str, codes: &BTreeSet<&str>) -> Vec<usize> {
    let text = &text[..text.find("#[cfg(test)]").unwrap_or(text.len())];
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
    assert!(files.len() > 100, "found {} sources", files.len());
    let mut offending = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for line in tables(&text, &codes) {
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
    let tested = format!("fn a() {{}}\n#[cfg(test)]\nconst USAGE_CODES: &[&str] = &[{three}];");
    assert_eq!(tables(&tested, &codes), Vec::<usize>::new());
}
