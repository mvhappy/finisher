//! `fin-eval score|check-task` (plan 7H Frozen interfaces).

use std::path::Path;
use std::process::ExitCode;

use fin_eval::EvalTask;
use fin_eval::score::{ScoreFiles, score_files};

const USAGE: &str = "usage: fin-eval score --task task.json --snapshot snap.json [--setup setup.json] \
[--words words.json] [--layouts layouts.json] [--history history.json] --record record.json [--reference reference.json]
       fin-eval check-task <dir>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("check-task") if args.len() == 2 => check_task(Path::new(&args[1])),
        Some("score") => score(&args[1..]),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Scores one run: prints the `Score` JSON, or exits 1 with the task error.
fn score(args: &[String]) -> ExitCode {
    let mut files = ScoreFiles::default();
    let mut record = None;
    let mut task = None;
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let Some(value) = it.next() else {
            eprintln!("{flag}: needs a file\n{USAGE}");
            return ExitCode::from(2);
        };
        let path = Some(Path::new(value).to_path_buf());
        match flag.as_str() {
            "--task" => task = path,
            "--record" => record = path,
            "--snapshot" => files.snapshot = path,
            "--setup" => files.setup = path,
            "--words" => files.words = path,
            "--layouts" => files.layouts = path,
            "--history" => files.history = path,
            "--reference" => files.reference = path,
            _ => {
                eprintln!("unknown option {flag}\n{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let (Some(task), Some(record)) = (task, record) else {
        eprintln!("score needs --task and --record\n{USAGE}");
        return ExitCode::from(2);
    };
    files.task = task;
    files.record = record;
    match score_files(&files) {
        Ok(score) => {
            println!(
                "{}",
                serde_json::to_string(&score).expect("a score serialises")
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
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
