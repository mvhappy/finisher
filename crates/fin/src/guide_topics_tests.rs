//! The bundled skill topics (plan 7G Task 8): every `fin …` they show, in a fenced block or in
//! backticks, is parsed by this `fin`'s own command-line parser, so an example that clap would
//! refuse (a required flag missing, a value of the wrong kind) fails here, not in a reader's
//! shell. `tests/cli_guide.rs` checks the same lines against `fin schema commands`.

use super::*;

const SKILLS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../apps/finisherd/src/agent/skills"
);

/// Each `fin …` of a Markdown text: lines of fenced blocks that start with `fin `, and inline
/// code spans that do.
fn invocations(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            let l = line.trim();
            if l.starts_with("fin ") {
                out.push(l.to_string());
            }
            continue;
        }
        for (i, span) in line.split('`').enumerate() {
            if i % 2 == 1 && span.starts_with("fin ") {
                out.push(span.to_string());
            }
        }
    }
    out
}

/// Shell words: spaces split, double quotes group.
fn words(s: &str) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut any) = (false, false);
    for ch in s.chars() {
        match ch {
            '"' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any {
                    out.push(OsString::from(std::mem::take(&mut cur)));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    assert!(!quoted, "unclosed quote in {s}");
    if any {
        out.push(OsString::from(cur));
    }
    out
}

/// `Err` with clap's message when this `fin` refuses the line.
fn clap_check(line: &str) -> Result<(), String> {
    configure(Cli::command())
        .try_get_matches_from(words(line))
        .map(|_| ())
        .map_err(|e| e.to_string().lines().next().unwrap_or_default().to_string())
}

#[test]
fn every_fin_invocation_in_topics_parses_with_clap() {
    let mut files: Vec<_> = std::fs::read_dir(SKILLS)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    assert!(files.len() >= 20, "{files:?}");
    let (mut bad, mut checked) = (Vec::new(), 0);
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for line in invocations(&text) {
            checked += 1;
            if let Err(e) = clap_check(&line) {
                bad.push(format!("{name}: {line}: {e}"));
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new());
    assert!(checked > 200, "{checked} invocations");
}

#[test]
fn the_clap_check_refuses_a_trim_without_its_bound() {
    assert!(clap_check("fin clip trim c4").is_err());
    assert!(clap_check("fin clip trim c4 --end -0.5s --mode roll").is_ok());
    assert!(clap_check("fin nothing").is_err());
}
