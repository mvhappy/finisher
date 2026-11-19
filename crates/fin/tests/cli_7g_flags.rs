//! Plan 7G Task 1: the codes 7G reserves and the size of the map. The flag contract of the 7G
//! commands (Decisions 1–2) is `new_7g_rows_flags` in `src/registry_agent_tests.rs`, which reads
//! `AGENT7G_COMMANDS` itself.

mod support;

use support::{fin, real_tempdir, repo_root};

fn source(rel: &str) -> String {
    std::fs::read_to_string(repo_root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The string literals of `const <name>: &[&str] = &[ … ];` in `text`, comments left out.
fn str_list(text: &str, name: &str) -> Vec<String> {
    let start = text
        .find(&format!("const {name}: &[&str] = &["))
        .unwrap_or_else(|| panic!("no const {name}"));
    let body = &text[start..];
    let body = &body[..body
        .find("];")
        .unwrap_or_else(|| panic!("{name} does not end"))];
    body.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .flat_map(|l| {
            l.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

#[test]
fn codes_reserved() {
    let agent = source("crates/fin/src/output_codes_agent.rs");
    let validation = str_list(&agent, "AGENT_VALIDATION_CODES");
    let ts = source("apps/finisherd/src/console/exit-codes.ts");
    for code in ["ASSET_UPDATE_INVALID", "GUIDE_TOPIC_UNKNOWN"] {
        assert!(
            validation.iter().any(|c| c == code),
            "{code}: exit 3 in output_codes_agent.rs"
        );
        assert!(
            ts.contains(&format!("\"{code}\"")),
            "{code}: in console/exit-codes.ts"
        );
    }
}

#[test]
fn map_margin_recorded() {
    let (_guard, dir) = real_tempdir();
    let run = fin(&dir, &dir, &[]);
    assert_eq!(run.code, 0, "{}", run.stdout);
    let tokens = run.stdout.len() / 4;
    // The margin under 1,500 tokens that Task 1 records in the 7G tracker (`.work/`).
    eprintln!(
        "map: {} chars, {tokens} tokens (chars/4), margin {}",
        run.stdout.len(),
        1500 - tokens as i64
    );
    assert!(tokens < 1500, "map is {tokens} tokens");
}
