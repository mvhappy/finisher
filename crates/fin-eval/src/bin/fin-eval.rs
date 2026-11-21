//! `fin-eval score|check-task` (plan 7H Frozen interfaces).

use std::path::Path;
use std::process::ExitCode;

use fin_eval::EvalTask;
use fin_eval::score::{ScoreFiles, score_files};

const USAGE: &str = "usage: fin-eval score --task task.json --snapshot snap.json [--setup setup.json] \
[--words words.json] [--layouts layouts.json] [--history history.json] [--replays replays.json] --record record.json [--reference reference.json]
       fin-eval check-task <dir>
exit 0 ok
exit 1 a task error: the task or one of its checks is wrong, so the run cannot be scored
exit 2 a usage error: a bad or missing option
exit 3 an input error: an input file is missing, unreadable or not what it should be";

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

/// Scores one run: prints the `Score` JSON, or exits with the error's code (see `USAGE`).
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
            "--replays" => files.replays = path,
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
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(e.exit_code())
        }
    }
}

/// Validates `<dir>/task.json` (and that its `reference` file exists): prints `ok` or the errors.
fn check_task(dir: &Path) -> ExitCode {
    let path = dir.join("task.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{}: {e}", path.display());
            return ExitCode::from(3); // an unreadable input, as in `score`
        }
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
