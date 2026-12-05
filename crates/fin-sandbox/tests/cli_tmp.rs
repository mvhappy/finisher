//! Claude Code's CLI temporary directory (`AgentInput.cli_tmp`, `CLAUDE_CODE_TMPDIR`; #189, judge
//! decision 2026-11-29): outside server data, under `fin-cli-<hash>/<session id>` in the OS
//! temporary directory. The `agent` profile grants the session's own folder read and write, and
//! nothing else of its parent; one that lies in a denied path refuses the session.
#![cfg(unix)]

use std::path::PathBuf;

use fin_core::events::payloads::agent::{AgentMode, Harness};
use fin_sandbox::profile::for_os;
use fin_sandbox::{AgentInput, Os};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn input() -> AgentInput {
    AgentInput {
        session_id: "s1".into(),
        mode: AgentMode::Draft,
        harness: Harness::ClaudeCode,
        project_dir: p("/r/p"),
        workspace_dir: p("/r/p/workspace/s1"),
        shared_dir: Some(p("/r/p/workspace/shared")),
        library_roots: vec![],
        session_dir: p("/r/data/agents/s1"),
        cli_home: vec![],
        secret_files: vec![],
        cli_tmp: Some(p("/t/fin-cli-0123456789abcdef/s1")),
        program: None,
        helper: None,
        package_manifest: None,
        toolchains: vec![],
        server_data: p("/r/data"),
        home: p("/h"),
        fin: None,
    }
}

#[test]
fn the_sessions_own_cli_tmp_is_read_and_written_its_siblings_are_not() {
    for os in [Os::Linux, Os::Macos] {
        let policy = for_os::agent(os, &input()).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        let own = p("/t/fin-cli-0123456789abcdef/s1/claude-paste-1.txt");
        assert!(policy.readable(&own), "{os:?}");
        assert!(policy.writable(&own), "{os:?}");
        let other = p("/t/fin-cli-0123456789abcdef/s2/claude-paste-1.txt");
        assert!(!policy.readable(&other), "{os:?}");
        assert!(!policy.writable(&other), "{os:?}");
    }
}

#[test]
fn a_cli_tmp_in_a_denied_path_refuses() {
    for os in [Os::Linux, Os::Macos] {
        for at in ["/r/data/agents/s1/cli", "/h/.ssh/t"] {
            let mut i = input();
            i.cli_tmp = Some(p(at));
            assert!(for_os::agent(os, &i).is_err(), "{os:?} {at}");
        }
        let mut i = input();
        i.cli_tmp = Some(p("relative/t"));
        assert!(for_os::agent(os, &i).is_err(), "{os:?} relative");
    }
}

#[test]
fn its_shape_is_checked_its_name_the_session_its_parent_fin_cli() {
    for os in [Os::Linux, Os::Macos] {
        for at in [
            // Not named for the session.
            "/t/fin-cli-0123456789abcdef/s2",
            // Not under a `fin-cli-*` parent.
            "/t/other/s1",
        ] {
            let mut i = input();
            i.cli_tmp = Some(p(at));
            assert!(for_os::agent(os, &i).is_err(), "{os:?} {at}");
        }
        // Over the home (or a denied path): it would grant all of it.
        let mut i = input();
        i.home = p("/t/fin-cli-0123456789abcdef/s1/h");
        assert!(for_os::agent(os, &i).is_err(), "{os:?} over the home");
    }
}

#[test]
fn absent_it_grants_nothing_more() {
    let mut i = input();
    i.cli_tmp = None;
    let policy = for_os::agent(Os::Linux, &i).expect("policy");
    assert!(!policy.readable(&p("/t/fin-cli-0123456789abcdef/s1/x")));
}
