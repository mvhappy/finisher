//! Secret files the user's environment names (`AgentInput.secret_files`, `SOPS_AGE_KEY_FILE`;
//! #189): one inside a granted root (a base toolchain root such as `/private/etc`, a user
//! toolchain, the CLI's own home) is carved out of it rather than refusing the session: the
//! policy builds, the file is not readable and its siblings are. Both mechanisms carve a file
//! (Seatbelt by a deeper deny, Landlock by `enumerate`'s expansion around it), so the model is
//! the same on every OS.
#![cfg(unix)]

use std::path::PathBuf;

use fin_core::events::payloads::agent::{AgentMode, Harness};
use fin_sandbox::profile::for_os;
use fin_sandbox::{AgentInput, Os};

fn p(s: &str) -> PathBuf {
    PathBuf::from(s)
}

fn input(harness: Harness) -> AgentInput {
    AgentInput {
        session_id: "s1".into(),
        mode: AgentMode::Draft,
        harness,
        project_dir: p("/r/p"),
        workspace_dir: p("/r/p/workspace/s1"),
        shared_dir: Some(p("/r/p/workspace/shared")),
        library_roots: vec![],
        session_dir: p("/r/data/agents/s1"),
        cli_home: vec![],
        secret_files: vec![],
        cli_tmp: None,
        program: None,
        helper: None,
        package_manifest: None,
        toolchains: vec![p("/private/etc"), p("/h/.nvm")],
        server_data: p("/r/data"),
        home: p("/h"),
        fin: None,
    }
}

#[test]
fn a_secret_file_inside_a_toolchain_root_is_carved_out() {
    for os in [Os::Linux, Os::Macos] {
        let mut i = input(Harness::Codex);
        i.secret_files = vec![p("/private/etc/sops/age/keys.txt"), p("/h/.nvm/age.txt")];
        let policy = for_os::agent(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        for f in ["/private/etc/sops/age/keys.txt", "/h/.nvm/age.txt"] {
            assert!(!policy.readable(&p(f)), "{os:?} {f}");
        }
        for f in [
            "/private/etc/hosts",
            "/private/etc/sops/age/other",
            "/h/.nvm/nvm.sh",
        ] {
            assert!(policy.readable(&p(f)), "{os:?} {f}");
        }
    }
}

#[test]
fn a_secret_file_inside_the_cli_home_is_carved_out_for_the_cli_process() {
    for os in [Os::Linux, Os::Macos] {
        let mut i = input(Harness::ClaudeCode);
        i.cli_home = vec![p("/h/.claude"), p("/h/.claude.json")];
        i.secret_files = vec![p("/h/.claude/age/keys.txt")];
        let policy = for_os::agent(os, &i).unwrap_or_else(|e| panic!("{os:?}: {e}"));
        assert!(!policy.readable(&p("/h/.claude/age/keys.txt")), "{os:?}");
        assert!(policy.readable(&p("/h/.claude/settings.json")), "{os:?}");
    }
}
