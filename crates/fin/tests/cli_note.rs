//! `fin note` (plan 7G Task 7, Decision 17) against a real `finisherd` (`support::agent_host`):
//! a session's own note is a `note` node of its run and the file `workspace/<session>/notes/
//! <seq>.md`, answered as `{node, file}`; `-` reads stdin; over 16 KiB is `INVALID_REQUEST
//! {field: text}`; a person is `SCOPE_DENIED {reason: noSession}`; a `plan` session may note (the
//! server writes the file); a note is no project write, so `--idem-key` and `--dry-run` are the
//! flag guard's `USAGE`. The notes show in `fin context`.

mod support;

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use support::agent_host::{AgentHost, Session};
use support::{Run, assert_error, fin_cmd, finish, ok};

/// `fin note -` as `s`, `input` on its stdin.
fn note_stdin(host: &AgentHost, s: &Session, cwd: &Path, input: &[u8]) -> Run {
    let args = ["note", "-"];
    let mut cmd = fin_cmd(&host.server.sd, cwd, &args);
    cmd.env("FIN_CREDENTIAL", &s.credential)
        .env("FIN_SERVER", &host.server.socket)
        .stdin(Stdio::piped());
    if let Some(dir) = &s.project_dir {
        cmd.env("FIN_PROJECT_DIR", dir);
    }
    let mut child = cmd.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    // `fin` reads one byte past the limit and stops: ignore a broken pipe.
    let _ = stdin.write_all(input);
    drop(stdin);
    finish(&args, child.wait_with_output().unwrap())
}

fn notes_dir(dir: &Path, s: &Session) -> std::path::PathBuf {
    dir.join("workspace").join(&s.id).join("notes")
}

#[test]
fn note_appends_node_and_file() {
    let Some(host) = AgentHost::start("note_appends_node_and_file") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let a = ok(host.agent(&s, &ws, &["note", "the intro is the weak spot"]));
    assert_eq!(
        a["file"],
        format!("workspace/{}/notes/0001.md", s.id),
        "{a}"
    );
    assert!(a["node"].is_string(), "{a}");
    assert_eq!(
        std::fs::read_to_string(dir.join(a["file"].as_str().unwrap())).unwrap(),
        "the intro is the weak spot"
    );
    let b = ok(host.agent(&s, &ws, &["note", "second"]));
    assert_eq!(
        b["file"],
        format!("workspace/{}/notes/0002.md", s.id),
        "{b}"
    );
    // The notes are in `fin context`, newest first.
    let c = ok(host.agent(&s, &ws, &["context"]));
    assert_eq!(c["notes"]["count"], 2, "{c}");
    assert_eq!(c["notes"]["newest"][0]["node"], b["node"], "{c}");
    assert_eq!(c["notes"]["newest"][0]["text"], "second", "{c}");
    assert_eq!(
        c["notes"]["newest"][1]["text"], "the intro is the weak spot",
        "{c}"
    );
}

#[test]
fn note_reads_stdin() {
    let Some(host) = AgentHost::start("note_reads_stdin") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let a = ok(note_stdin(&host, &s, &ws, "two\nlines é\n".as_bytes()));
    assert_eq!(
        std::fs::read_to_string(dir.join(a["file"].as_str().unwrap())).unwrap(),
        "two\nlines é\n"
    );
}

#[test]
fn note_size_limit() {
    let Some(host) = AgentHost::start("note_size_limit") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    ok(note_stdin(&host, &s, &ws, &vec![b'a'; 16 * 1024]));
    // One byte over, from stdin (read one past the limit) and as an argument.
    let over = note_stdin(&host, &s, &ws, &vec![b'a'; 16 * 1024 + 1]);
    assert_error(&over, 3, "INVALID_REQUEST");
    assert_eq!(
        over.json["error"]["details"]["field"], "text",
        "{}",
        over.stdout
    );
    // The cap cutting a two-byte character in half is still the size refusal, never USAGE.
    let mut split = vec![b'a'; 16 * 1024];
    split.extend_from_slice("é".as_bytes());
    let cut = note_stdin(&host, &s, &ws, &split);
    assert_error(&cut, 3, "INVALID_REQUEST");
    assert_eq!(
        cut.json["error"]["details"]["field"], "text",
        "{}",
        cut.stdout
    );
    let long = "a".repeat(16 * 1024 + 1);
    let arg = host.agent(&s, &ws, &["note", &long]);
    assert_error(&arg, 3, "INVALID_REQUEST");
    assert_eq!(arg.json["error"]["details"]["field"], "text");
    let files = std::fs::read_dir(notes_dir(&dir, &s)).unwrap();
    assert_eq!(files.count(), 1, "only the note that fit was written");
}

#[test]
fn note_from_person_refused() {
    let Some(host) = AgentHost::start("note_from_person_refused") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let refused = host.fin(&dir, &["note", "I am a person"]);
    assert_error(&refused, 7, "SCOPE_DENIED");
    assert_eq!(
        refused.json["error"]["details"]["reason"], "noSession",
        "{}",
        refused.stdout
    );
    assert!(!notes_dir(&dir, &s).exists());
}

#[test]
fn note_in_plan_mode_allowed() {
    let Some(host) = AgentHost::start("note_in_plan_mode_allowed") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "plan");
    let ws = host.workspace(&dir, &s);
    let a = ok(host.agent(&s, &ws, &["note", "plan: trim, then colour"]));
    assert_eq!(
        std::fs::read_to_string(dir.join(a["file"].as_str().unwrap())).unwrap(),
        "plan: trim, then colour"
    );
}

#[test]
fn note_not_keyed() {
    let Some(host) = AgentHost::start("note_not_keyed") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let keyed = host.agent(&s, &ws, &["note", "x", "--idem-key", "k1"]);
    assert_error(&keyed, 2, "USAGE");
    assert_eq!(keyed.json["error"]["details"]["flag"], "idem-key");
    // Not a project write: there is no plan to show, so `--dry-run` is refused too.
    let dry = host.agent(&s, &ws, &["note", "x", "--dry-run"]);
    assert_error(&dry, 2, "USAGE");
    assert_eq!(dry.json["error"]["details"]["flag"], "dry-run");
    assert!(!notes_dir(&dir, &s).exists());
}
