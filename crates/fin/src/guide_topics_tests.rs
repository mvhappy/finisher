//! The bundled skill topics (plan 7G Task 8): every `fin …` they show, in a fenced block or in
//! backticks, is parsed by this `fin`'s own command-line parser, so an example that clap would
//! refuse (a required flag missing, a value of the wrong kind) fails here, not in a reader's
//! shell. `tests/cli_guide.rs` checks the same lines against `fin schema commands`. Bundled
//! content uses current command names (arch D54): a line that runs only through a command alias
//! fails here, and so does any `fin` line of the bundled eval tasks (`evals/tasks/*/task.json`).

use super::*;

const SKILLS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../resources/plugins/bundled/agents/skills"
);
const EVAL_TASKS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../evals/tasks");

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

/// `Err` when the line names a command by an old name (live or retired) in `rows`, else
/// [`clap_check`].
fn current_check<'a>(
    rows: impl IntoIterator<Item = &'a crate::registry::Command>,
    line: &str,
) -> Result<(), String> {
    let cli = configure(Cli::command());
    match crate::registry_alias::rewrite_in(rows, &cli, &words(line)) {
        Err(e) => Err(format!("an old command name: {}", e.message)),
        Ok((_, Some(notice))) => Err(format!("an old command name: {notice}")),
        Ok((_, None)) => clap_check(line),
    }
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
            if let Err(e) = current_check(crate::registry::commands(), &line) {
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

/// Every `fin` line of the bundled eval tasks (their `setup`, but a `--generate` line and a
/// `--label <name>` prefix, and their `oracle`) names a current command and parses (arch D54,
/// plan step 2.1).
#[test]
fn every_fin_line_of_the_eval_tasks_names_a_current_command() {
    let mut dirs: Vec<_> = std::fs::read_dir(EVAL_TASKS)
        .unwrap()
        .map(|e| e.unwrap().path().join("task.json"))
        .filter(|p| p.exists())
        .collect();
    dirs.sort();
    assert!(dirs.len() >= 5, "{dirs:?}");
    let (mut bad, mut checked) = (Vec::new(), 0);
    for path in dirs {
        let task: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let lines = ["setup", "oracle"]
            .iter()
            .flat_map(|k| task[*k].as_array().cloned().unwrap_or_default());
        for argv in lines {
            let mut argv: Vec<String> = serde_json::from_value(argv).unwrap();
            // The harness's own setup words (`packages/eval/src/setup.ts`): a generated file is
            // no `fin` line, and `--label <name>` before one names its transaction.
            if argv.first().is_some_and(|w| w == "--generate") {
                continue;
            }
            if argv.first().is_some_and(|w| w == "--label") {
                argv.drain(..2.min(argv.len()));
            }
            let line = std::iter::once("fin".to_string())
                .chain(argv.iter().map(|w| {
                    if w.contains(' ') {
                        format!("\"{w}\"")
                    } else {
                        w.clone()
                    }
                }))
                .collect::<Vec<_>>()
                .join(" ");
            checked += 1;
            if let Err(e) = current_check(crate::registry::commands(), &line) {
                bad.push(format!("{}: {line}: {e}", path.display()));
            }
        }
    }
    assert_eq!(bad, Vec::<String>::new());
    assert!(checked > 10, "{checked} lines");
}

#[test]
fn the_current_name_check_refuses_an_old_name() {
    use crate::registry_alias::fixture;
    let rows: Vec<crate::registry::Command> = crate::registry::commands()
        .map(|c| crate::registry::Command {
            aliases: fixture::aliases_of(c.name),
            ..*c
        })
        .collect();
    assert_eq!(current_check(&rows, "fin track add --kind audio"), Ok(()));
    let live = current_check(&rows, "fin lane add --kind audio").unwrap_err();
    assert!(
        live.contains("lane.add") && live.contains("track.add"),
        "{live}"
    );
    let retired = current_check(&rows, "fin --branch b track create --kind audio").unwrap_err();
    assert!(
        retired.contains("track.create") && retired.contains("track.add"),
        "{retired}"
    );
}
