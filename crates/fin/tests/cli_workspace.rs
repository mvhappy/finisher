//! `fin workspace ls|gc` (plan 7G Task 11, Decisions 12 and 13) against a real `finisherd`
//! (`support::agent_host`): a session lists its own folder and `shared/` by default and the
//! project's with `--all`; `gc` lists first, the server's built-in `builtin.workspace-gc` asks a
//! person (exit 8, the fix naming `fin workspace gc --list <hash>`), and once approved that list
//! is deleted, a file added since kept; `--dry-run` only lists; a `plan` session's gc is
//! `MODE_FORBIDS`; neither command takes `--idem-key`. The server's rules, races and history are
//! `apps/finisherd/test/workspace-*.test.ts`'s.

use crate::support;

use std::path::Path;

use support::agent_host::{AgentHost, Session};
use support::{assert_error, ok};

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    // Two minutes old: `--older 1m` keeps it a candidate.
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(120);
    std::fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(then)
        .unwrap();
}

/// An ended session with two drafts.
fn ended(host: &AgentHost, dir: &Path, project: &str) -> Session {
    let s = host.open(project, "draft");
    host.end(&s);
    write(dir, &format!("workspace/{}/a.png", s.id), "a");
    write(dir, &format!("workspace/{}/b.png", s.id), "b");
    s
}

fn paths(v: &serde_json::Value, key: &str) -> Vec<String> {
    v[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.get("path").unwrap_or(f).as_str().unwrap().to_string())
        .collect()
}

#[test]
fn ls_own_workspace_and_shared() {
    let Some(host) = AgentHost::start("ls_own_workspace_and_shared") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let other = ended(&host, &dir, &project);
    write(&dir, &format!("workspace/{}/mine.png", s.id), "m");
    write(&dir, "workspace/shared/look/f.png", "f");
    let own = ok(host.agent(&s, &ws, &["workspace", "ls"]));
    assert_eq!(
        paths(&own, "files"),
        [
            format!("workspace/{}/mine.png", s.id),
            "workspace/shared/look/f.png".to_string()
        ],
        "{own}"
    );
    assert_eq!(own["files"][0]["session"], s.id.as_str());
    assert_eq!(own["files"][0]["registered"], false);
    // ls_all_project: the whole workspace.
    let all = ok(host.agent(&s, &ws, &["workspace", "ls", "--all"]));
    assert_eq!(paths(&all, "files").len(), 4, "{all}");
    let one = ok(host.agent(&s, &ws, &["workspace", "ls", "--session", &other.id]));
    assert_eq!(paths(&one, "files").len(), 2, "{one}");
    let both = host.agent(
        &s,
        &ws,
        &["workspace", "ls", "--all", "--session", &other.id],
    );
    assert_error(&both, 2, "USAGE");
}

#[test]
fn gc_asks_then_deletes_exact_list() {
    let Some(host) = AgentHost::start("gc_asks_then_deletes_exact_list") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let gone = ended(&host, &dir, &project);
    // gc_dry_run_lists: `--dry-run` lists and deletes nothing.
    let dry = ok(host.agent(&s, &ws, &["workspace", "gc", "--dry-run"]));
    assert_eq!(dry["dryRun"], true, "{dry}");
    assert_eq!(dry["list"]["count"], 2, "{dry}");
    assert!(dir.join(format!("workspace/{}/a.png", gone.id)).exists());
    // The built-in gc ask (#731) asks: exit 8, the card's id and the list to delete once approved.
    let asked = host.agent(&s, &ws, &["workspace", "gc"]);
    assert_error(&asked, 8, "APPROVAL_PENDING");
    let hash = dry["list"]["hash"].as_str().unwrap();
    let fix = asked.json["error"]["fix"].as_str().unwrap();
    assert!(
        fix.contains(&format!("fin workspace gc --list {hash}")),
        "{fix}"
    );
    let card = asked.json["error"]["details"]["approval"].as_str().unwrap();
    write(&dir, &format!("workspace/{}/new.png", gone.id), "n");
    host.answer(card, "allow");
    let done = ok(host.agent(&s, &ws, &["workspace", "gc", "--list", hash]));
    assert_eq!(
        paths(&done, "deletedFiles"),
        [
            format!("workspace/{}/a.png", gone.id),
            format!("workspace/{}/b.png", gone.id)
        ],
        "{done}"
    );
    assert!(dir.join(format!("workspace/{}/new.png", gone.id)).exists());
}

#[test]
fn gc_from_plan_mode_refused() {
    let Some(host) = AgentHost::start("gc_from_plan_mode_refused") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "plan");
    let ws = host.workspace(&dir, &s);
    ended(&host, &dir, &project);
    for args in [
        &["workspace", "gc"][..],
        &["workspace", "gc", "--dry-run"][..],
    ] {
        let refused = host.agent(&s, &ws, args);
        assert_error(&refused, 7, "MODE_FORBIDS");
        assert_eq!(refused.json["error"]["details"]["command"], "workspace.gc");
    }
    ok(host.agent(&s, &ws, &["workspace", "ls"]));
}

#[test]
fn workspace_commands_not_keyed() {
    let Some(host) = AgentHost::start("workspace_commands_not_keyed") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    for cmd in ["ls", "gc"] {
        let keyed = host.agent(&s, &ws, &["workspace", cmd, "--idem-key", "k1"]);
        assert_error(&keyed, 2, "USAGE");
        assert_eq!(keyed.json["error"]["details"]["flag"], "idem-key");
    }
    // A person lists the whole workspace; `--older` takes days.
    let person = ok(host.fin(&dir, &["workspace", "gc", "--dry-run", "--older", "7d"]));
    assert_eq!(person["list"]["count"], 0, "{person}");
}

/// Review 6: the deletion names only the list, so after `--older` (or `--session`) the
/// repeat `fin workspace gc --list <hash>` is the card's request and the approval holds.
#[test]
fn gc_repeat_after_older_matches_the_card() {
    let Some(host) = AgentHost::start("gc_repeat_after_older_matches_the_card") else {
        return;
    };
    let (dir, project) = host.project();
    let s = host.open_running(&project, "draft");
    let ws = host.workspace(&dir, &s);
    let gone = ended(&host, &dir, &project);
    let asked = host.agent(&s, &ws, &["workspace", "gc", "--older", "1m"]);
    assert_error(&asked, 8, "APPROVAL_PENDING");
    let card = asked.json["error"]["details"]["approval"].as_str().unwrap();
    let fix = asked.json["error"]["fix"].as_str().unwrap();
    let hash = fix
        .split("--list ")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap();
    host.answer(card, "allow");
    let done = ok(host.agent(&s, &ws, &["workspace", "gc", "--list", hash]));
    assert_eq!(paths(&done, "deletedFiles").len(), 2, "{done}");
    assert!(!dir.join(format!("workspace/{}/a.png", gone.id)).exists());
}

/// Review 10: a person's `fin workspace gc` only lists, naming the command that deletes that
/// list; `--list` deletes it. Review 11: `--older` takes `<n>d|h|m` only.
#[test]
fn gc_by_a_person_lists_first() {
    let Some(host) = AgentHost::start("gc_by_a_person_lists_first") else {
        return;
    };
    let (dir, project) = host.project();
    let gone = ended(&host, &dir, &project);
    let listed = ok(host.fin(&dir, &["workspace", "gc"]));
    assert_eq!(listed["list"]["count"], 2, "{listed}");
    let hash = listed["list"]["hash"].as_str().unwrap();
    assert!(
        listed["fix"]
            .as_str()
            .unwrap()
            .contains(&format!("fin workspace gc --list {hash}")),
        "{listed}"
    );
    assert!(dir.join(format!("workspace/{}/a.png", gone.id)).exists());
    let done = ok(host.fin(&dir, &["workspace", "gc", "--list", hash]));
    assert_eq!(paths(&done, "deletedFiles").len(), 2, "{done}");
    for bad in ["7", "90s", "1:30"] {
        assert_error(
            &host.fin(&dir, &["workspace", "gc", "--older", bad]),
            2,
            "USAGE",
        );
    }
}

/// #731 review: a deleted session's folder left empty lists no file, yet `fin workspace gc`
/// offers it (`foldersTotal`) and `--list` removes it.
#[test]
fn gc_removes_an_emptied_deleted_session_folder() {
    let Some(host) = AgentHost::start("gc_removes_an_emptied_deleted_session_folder") else {
        return;
    };
    let (dir, project) = host.project();
    let gone = ended(&host, &dir, &project);
    let folder = dir.join(format!("workspace/{}", gone.id));
    for f in ["a.png", "b.png"] {
        std::fs::remove_file(folder.join(f)).unwrap();
    }
    std::fs::create_dir(folder.join("sub")).unwrap();
    host.delete(&gone);
    let listed = ok(host.fin(&dir, &["workspace", "gc"]));
    assert_eq!(listed["list"]["count"], 0, "{listed}");
    // The dry run names the session's folder; the deletion removes it and its emptied `sub/`.
    assert_eq!(listed["foldersTotal"], 1, "{listed}");
    let hash = listed["list"]["hash"].as_str().unwrap();
    assert!(
        listed["fix"]
            .as_str()
            .unwrap()
            .contains(&format!("fin workspace gc --list {hash}")),
        "{listed}"
    );
    assert!(folder.exists());
    let done = ok(host.fin(&dir, &["workspace", "gc", "--list", hash]));
    assert_eq!(done["foldersTotal"], 2, "{done}");
    assert!(!folder.exists(), "{done}");
}
