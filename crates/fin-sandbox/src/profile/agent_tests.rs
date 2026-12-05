//! The agent profile's own tests (moved out of `agent.rs`, which the 600-line limit bounds).
use super::*;
use std::path::Path;

fn input(root: &Path) -> AgentInput {
    let project = root.join("p");
    let data = root.join("data");
    AgentInput {
        session_id: "s1".into(),
        mode: AgentMode::Draft,
        harness: Harness::Codex,
        workspace_dir: project.join("workspace").join("s1"),
        shared_dir: Some(project.join("workspace").join("shared")),
        project_dir: project,
        library_roots: vec![],
        session_dir: data.join("agents").join("s1"),
        cli_home: vec![],
        secret_files: vec![],
        cli_tmp: None,
        program: None,
        helper: None,
        package_manifest: None,
        toolchains: vec![],
        server_data: data,
        home: root.join("home"),
        fin: None,
    }
}

#[test]
fn a_toolchain_root_over_the_home_or_a_denied_path_is_refused() {
    // A process's `extraRead` (the CLI's install, plan 7D Task 14 review) joins the
    // toolchains: a root that holds the home or a denied path would hand the session
    // everything else beside it (deny_read takes out only the listed paths).
    let root = PathBuf::from(if cfg!(windows) { "C:\\r" } else { "/r" });
    let top = PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" });
    let home = root.join("home");
    let mut i = input(&root);
    i.harness = Harness::ClaudeCode;
    // The host's own family: another family's device paths are not absolute here.
    let os = if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
    // Over a denied path of the host's family (`sensitive_home`).
    let over_denied = if cfg!(windows) {
        [home.join("AppData"), home.join("AppData").join("Roaming")]
    } else {
        [home.join(".config"), home.join(".local").join("share")]
    };
    for bad in [
        top,
        root.clone(),
        home.clone(),
        over_denied[0].clone(),
        over_denied[1].clone(),
        root.join("p"),
        root.join("data").join(".."),
    ] {
        i.toolchains = vec![bad.clone()];
        let e = agent_on(os, &i).unwrap_err().to_string();
        assert!(e.contains("toolchains"), "{bad:?}: {e}");
    }
    for ok in [
        home.join(".local")
            .join("share")
            .join("claude")
            .join("versions"),
        home.join("claude"),
        root.join("opt").join("claude"),
    ] {
        i.toolchains = vec![ok.clone()];
        assert!(agent_on(os, &i).is_ok(), "{ok:?}");
    }
}

#[test]
fn the_guards_deny_list_is_the_policys_on_every_os() {
    // Drift test (review 7D opus-r3 S6): Finisher's unconfined file-tool guard takes
    // `agent_deny_read` (napi `sandboxAgentDenyRead`); the policy's `deny_read` must be that
    // list exactly, less only what a CLI process's own home lifts.
    let root = PathBuf::from(if cfg!(windows) { "C:\\r" } else { "/r" });
    for os in [Os::Linux, Os::Macos, Os::Windows] {
        if cfg!(windows) != (os == Os::Windows) {
            continue;
        }
        for harness in [Harness::ClaudeCode, Harness::Codex, Harness::Fake] {
            let mut i = input(&root);
            i.harness = harness;
            // `finish` sorts the policy's lists: compared as sorted.
            let sorted = |mut v: Vec<PathBuf>| {
                v.sort();
                v.dedup();
                v
            };
            let list = agent_deny_read(os, &i).unwrap();
            assert_eq!(
                sorted(agent_on(os, &i).unwrap().deny_read),
                sorted(list.clone()),
                "{os:?} {harness:?}"
            );
            assert!(list.contains(&i.server_data), "{os:?}");
            for f in CLAUDE_PROJECT_FILES {
                let p = under(&i.project_dir, f);
                assert_eq!(
                    list.contains(&p),
                    harness == Harness::ClaudeCode,
                    "{os:?} {harness:?} {f}"
                );
            }
            if os != Os::Windows && harness != Harness::Fake {
                i.cli_home = cli_homes(harness)
                    .iter()
                    .map(|f| under(&i.home, f))
                    .collect();
                let lifted: Vec<PathBuf> = list
                    .iter()
                    .filter(|d| !i.cli_home.iter().any(|r| d.starts_with(r)))
                    .cloned()
                    .collect();
                assert_eq!(
                    sorted(agent_on(os, &i).unwrap().deny_read),
                    sorted(lifted),
                    "{os:?} {harness:?} lifted"
                );
            }
        }
    }
}

#[test]
fn every_os_denies_its_sensitive_paths() {
    let root = PathBuf::from(if cfg!(windows) { "C:\\r" } else { "/r" });
    for (os, rel) in [
        (Os::Linux, ".mozilla"),
        (Os::Macos, "Library/Keychains"),
        (Os::Windows, "AppData/Roaming/Microsoft/Protect"),
    ] {
        // Each OS's device paths are absolute only on its own family.
        if cfg!(windows) != (os == Os::Windows) {
            continue;
        }
        let p = agent_on(os, &input(&root)).unwrap();
        assert!(
            p.deny_read.contains(&under(&root.join("home"), rel)),
            "{os:?}"
        );
        assert!(
            p.deny_read.contains(&under(&root.join("home"), ".codex")),
            "{os:?}"
        );
    }
}

#[test]
fn claude_code_reads_its_own_list_and_no_other_harness_does() {
    let root = PathBuf::from(if cfg!(windows) { "C:\\r" } else { "/r" });
    let mut claude = input(&root);
    claude.harness = Harness::ClaudeCode;
    if cfg!(windows) {
        return; // macOS's and Linux's device paths are not absolute on Windows
    }
    for mode in [AgentMode::Draft, AgentMode::Plan] {
        claude.mode = mode;
        let p = agent_on(Os::Macos, &claude).unwrap();
        assert!(
            !p.read_roots().iter().any(|r| r.starts_with("/proc")),
            "macOS lists nothing yet"
        );
    }
    let own: Vec<PathBuf> = crate::data::toolchain_harness(Os::Linux, Harness::ClaudeCode)
        .into_iter()
        .map(PathBuf::from)
        .collect();
    assert!(own.contains(&PathBuf::from("/proc/stat")));
    let p = agent_on(Os::Linux, &claude).unwrap();
    for e in &own {
        assert!(p.read_roots().contains(e), "{}", e.display());
    }
    let other = agent_on(Os::Linux, &input(&root)).unwrap();
    assert!(!other.read_roots().contains(&PathBuf::from("/proc/stat")));
}
