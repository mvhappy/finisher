//! `fin-eval score|check-task` (plan 7H Frozen interfaces).

use std::path::Path;
use std::process::ExitCode;

use fin_eval::EvalTask;

const USAGE: &str = "usage: fin-eval score --task task.json --snapshot snap.json --setup setup.json \
--words words.json --layouts layouts.json --history history.json --record record.json [--reference reference.json]
       fin-eval check-task <dir>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("check-task") if args.len() == 2 => check_task(Path::new(&args[1])),
        Some("score") => {
            eprintln!("fin-eval score: not implemented until Task 5 of plan 7H");
            ExitCode::from(1)
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Validates `<dir>/task.json` (and that its `reference` file exists): prints `ok` or the errors.
fn check_task(dir: &Path) -> ExitCode {
    let path = dir.join("task.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => return fail(&format!("{}: {e}", path.display())),
    };
    let task = match EvalTask::from_json(&text) {
        Ok(t) => t,
        Err(e) => return fail(&format!("{}: {e}", path.display())),
    };
    if let Some(reference) = &task.reference
        && !dir.join(reference).is_file()
    {
        return fail(&format!(
            "{}: `reference` names {reference}, which is not a file beside task.json",
            path.display()
        ));
    }
    println!("ok");
    ExitCode::SUCCESS
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("{msg}");
    ExitCode::from(1)
}
