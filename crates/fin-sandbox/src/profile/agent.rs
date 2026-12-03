//! The `agent` profile (spec §8.1, §8.5, §8.6; plan 7C Decision 6).
//!
//! Reads, by allow-list: the toolchains, the project folder (other sessions' workspaces of
//! the same project included: owner decision 2026-11-08), the referenced library roots, the
//! session directory's `credential.json`, `settings/`, `tmp/`, `provider/` and `git/`, and, for
//! the CLI process alone, the CLI's own home (`cli_home`, spec §8.6.3, plan 7D Task 19).
//! Writes: the session's workspace, `workspace/shared/` (not in `plan`), `tmp/`, `provider/` and
//! the CLI's home (the CLI process only, in every mode). Protected: the project's state
//! (`.finisher/`, `assets/`, `finisher.project.json`, `finisher.rules.json`,
//! `finisher.remembered.json`) and the session's credential and settings. Denied as a second layer: server data (the session directory's
//! listed files are holes in it), the sensitive home paths (`~/.claude`, `~/.claude.json` and
//! `~/.codex` among them; a CLI process's own home roots are lifted for it alone) and, for
//! Claude Code, the project's `CLAUDE.md`, `CLAUDE.local.md` and `.claude/`.

use std::path::PathBuf;

use fin_core::events::payloads::agent::{AgentMode, Harness};

use super::codex_install;
use super::deny::{self, Deny, DenySource};
use super::{component, exactly, finish, not_over, not_under, path, paths, sensitive_home};
use crate::error::PolicyError;
use crate::inputs::{AgentInput, FinEndpoint};
use crate::policy::{Limits, Net, Os, Profile, ReadPolicy, SandboxPolicy, headless_devices, under};

/// The files and directories of the project only `finisherd` writes (arch §27.6, 7B rules).
pub const PROJECT_STATE: &[&str] = &[
    ".finisher",
    "assets",
    "finisher.project.json",
    "finisher.rules.json",
    // A project's remembered rules (#678): its denies apply with any trust of the project.
    "finisher.remembered.json",
];
/// What Claude Code would load from the project folder by itself (spec §4.5).
/// TODO(owner O1): denied to the CLI (the default), not loaded as the plain CLI would.
pub const CLAUDE_PROJECT_FILES: &[&str] = &["CLAUDE.md", "CLAUDE.local.md", ".claude"];
/// Each harness's CLI home under `home` (spec §8.6.1): the only denied paths its CLI process's
/// `cli_home` may lift, its own CLI's alone (`$CLAUDE_CONFIG_DIR` and `$CODEX_HOME` elsewhere
/// lift nothing).
fn cli_homes(h: Harness) -> &'static [&'static str] {
    match h {
        Harness::ClaudeCode => &[".claude", ".claude.json"],
        Harness::Codex => &[".codex"],
        Harness::Fake | Harness::Builtin | Harness::Plugin => &[],
    }
}
/// The session directory's entries the sandbox reads (spec §8.5); `blobs/` is not one.
const SESSION_READ: &[&str] = &["credential.json", "settings", "tmp", "provider", "git"];

pub fn agent(i: &AgentInput) -> Result<SandboxPolicy, PolicyError> {
    agent_on(Os::current(), i)
}

fn harness_dir(h: Harness) -> Result<&'static str, PolicyError> {
    match h {
        Harness::ClaudeCode => Ok("claudeCode"),
        Harness::Codex => Ok("codex"),
        Harness::Fake => Ok("fake"),
        Harness::Builtin | Harness::Plugin => Err(PolicyError::input(
            "harness",
            format!("{h:?} has no agent sandbox profile (the built-in agent needs none)"),
        )),
    }
}

pub fn agent_on(os: Os, i: &AgentInput) -> Result<SandboxPolicy, PolicyError> {
    harness_dir(i.harness)?;
    component("sessionId", &i.session_id)?;
    if i.session_id == "shared" {
        return Err(PolicyError::input(
            "sessionId",
            "\"shared\" names the shared workspace",
        ));
    }
    for (field, p) in [
        ("projectDir", &i.project_dir),
        ("workspaceDir", &i.workspace_dir),
        ("sessionDir", &i.session_dir),
        ("serverData", &i.server_data),
        ("home", &i.home),
    ] {
        path(field, p)?;
    }
    paths("sharedDir", &i.shared_dir)?;
    paths("cliHome", &i.cli_home)?;
    if os == Os::Windows && !i.cli_home.is_empty() {
        // TODO(owner O10): a CLI-only capability on Windows means the ACL broker walks the home
        // and rewrites the DACL of every object in it, the credential files included.
        return Err(PolicyError::input(
            "cliHome",
            "not on Windows: the CLI's home is never granted there (owner question O10)",
        ));
    }
    paths("toolchains", &i.toolchains)?;
    paths("secretFiles", &i.secret_files)?;
    paths("cliTmp", &i.cli_tmp)?;
    paths("libraryRoots", &i.library_roots)?;
    paths("program", &i.program)?;
    paths("helper", &i.helper)?;
    paths("packageManifest", &i.package_manifest)?;
    // Codex's code-mode host and its package's manifest (#831) come with a launched Codex only.
    for (field, f) in [
        ("helper", &i.helper),
        ("packageManifest", &i.package_manifest),
    ] {
        if f.is_some() && (i.harness != Harness::Codex || i.program.is_none()) {
            return Err(PolicyError::input(
                field,
                "only Codex's own, beside the launched program",
            ));
        }
    }

    // The manifest is granted as `packageManifest` alone (Codex review of fb9170507).
    if let Some(m) = i
        .package_manifest
        .as_ref()
        .filter(|m| i.toolchains.contains(m))
    {
        return Err(PolicyError::input(
            "packageManifest",
            format!(
                "{} is granted as packageManifest only, not a toolchain",
                m.display()
            ),
        ));
    }

    let workspaces = under(&i.project_dir, "workspace");
    exactly(
        "workspaceDir",
        &i.workspace_dir,
        &workspaces.join(&i.session_id),
    )?;
    if let Some(s) = &i.shared_dir {
        exactly("sharedDir", s, &workspaces.join("shared"))?;
    }
    exactly(
        "sessionDir",
        &i.session_dir,
        &under(&i.server_data, "agents").join(&i.session_id),
    )?;
    // Each deny path keeps the entry it comes from: one folder reached from two entries (`~/.codex`
    // a link to `~/.ssh`) is only as liftable as its strictest entry.
    let denies = cli_home(i, deny_entries(os, i)?)?;
    let deny = deny::paths_of(&denies);
    // Only the session's own files (and a CLI process's home) are holes in the denied paths.
    not_under("projectDir", [&i.project_dir], &deny)?;
    // A CLI installed inside its own home while that home stays denied (Codex's standalone
    // installer: `~/.codex/packages/standalone/releases/<release>/bin/codex`, for the probe or a
    // session on another `CODEX_HOME`; #874) is granted as that one regular file (`files`:
    // Seatbelt's `literal`, Landlock's file rule, each refusing a missing, non-regular or
    // hard-linked file), never its folder, and only as the program this launch starts (the
    // launcher holds `argv[0]` to it), the one `helper` it starts itself and its package's
    // manifest (below), each only where that program's Codex looks for it (Codex's code-mode host
    // and `codex-package.json`, #831; `codex_install`): `auth.json` named as a toolchain, or a
    // host of another install, is refused. Not on Windows, whose layer does not hold a file root
    // to one file (owner O10).
    let own_home: Vec<PathBuf> = if os == Os::Windows {
        vec![]
    } else {
        deny::cli_home_only(&denies)
    };
    let (install, toolchains): (Vec<&PathBuf>, Vec<&PathBuf>) =
        i.toolchains.iter().partition(|t| {
            let manifest = i.package_manifest.as_deref();
            let launched = i.program.as_ref().is_some_and(|p| {
                p == *t
                    || i.helper.as_ref() == Some(*t)
                        && codex_install::is_host_of(p, t, manifest, &own_home)
            });
            launched && own_home.iter().any(|h| t.starts_with(h) && *t != h)
        });
    not_under("toolchains", toolchains, &deny)?;
    let beside: Vec<PathBuf> = deny
        .iter()
        .filter(|d| !own_home.contains(d))
        .cloned()
        .collect();
    not_under("toolchains", install.iter().copied(), &beside)?;
    let mut files: Vec<PathBuf> = install.into_iter().cloned().collect();
    // The package manifest comes only as `packageManifest`, never as a toolchain (Codex review of
    // fb9170507: finisherd passes it at its own path, a regular file there, never a link's
    // target), and only as the launched program's own package's, never in a denied path. Always a
    // file root (Seatbelt's `literal`, Landlock's rule from the descriptor checked regular), so a
    // folder or link swapped in later grants nothing more (Codex review of 3bd3cfb15); one link
    // inside the denied home, like the host; elsewhere a package store's hard link is accepted
    // (mise's has two): finisherd holds its content as the `codex`'s release and its identity.
    let mut manifest_read = None;
    let mut one_link = files.clone();
    if let (Some(m), Some(p)) = (&i.package_manifest, &i.program) {
        if !codex_install::is_manifest_of(p, m) {
            return Err(PolicyError::input(
                "packageManifest",
                format!(
                    "{} is not the launched program's package manifest",
                    m.display()
                ),
            ));
        }
        let hole = own_home.iter().any(|h| m.starts_with(h) && m != h);
        not_under("packageManifest", [m], if hole { &beside } else { &deny })?;
        one_link.extend(hole.then(|| m.clone()));
        files.push(m.clone());
        manifest_read = Some(m.clone());
    }
    // Nor above one, or the home: a process's `extraRead` (the CLI's install, plan 7D Task 14)
    // is a toolchain, and `$HOME` or `/` there would grant all of it but `deny_read`. A secret
    // file (`secretFiles`, #189) may lie in one: it is carved out (Seatbelt's deeper deny,
    // Landlock's `enumerate`), so a key in `/etc` or `/opt/homebrew` refuses no session.
    let over: Vec<PathBuf> = deny
        .iter()
        .filter(|d| !i.secret_files.contains(d))
        .chain([&i.home])
        .cloned()
        .collect();
    not_over("toolchains", &i.toolchains, &over)?;
    let own = harness_reads(os, i.harness);
    not_under("harness toolchains", &own, &deny)?;
    not_under("libraryRoots", &i.library_roots, &deny)?;
    // The CLI temporary directory lies outside every denied path (#189): never a hole in one. Its
    // shape is `<base>/fin-cli-<hash>/<sessionId>`, and it holds no denied path nor the home.
    not_under("cliTmp", &i.cli_tmp, &deny)?;
    if let Some(t) = &i.cli_tmp {
        let named = t.file_name().is_some_and(|n| n == i.session_id.as_str());
        let parent = t
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("fin-cli-"));
        if !named || !parent {
            return Err(PolicyError::input(
                "cliTmp",
                "not `<base>/fin-cli-<hash>/<sessionId>`",
            ));
        }
        let mut over = deny.clone();
        over.push(i.home.clone());
        not_over("cliTmp", [t], &over)?;
    }

    let mut read: Vec<PathBuf> = i.toolchains.clone();
    read.extend(manifest_read);
    read.extend(own);
    read.push(i.project_dir.clone());
    read.extend(i.library_roots.iter().cloned());
    read.extend(SESSION_READ.iter().map(|f| under(&i.session_dir, f)));
    read.extend(i.cli_home.iter().cloned());
    read.extend(i.cli_tmp.iter().cloned());

    let mut write = vec![
        i.workspace_dir.clone(),
        under(&i.session_dir, "tmp"),
        under(&i.session_dir, "provider"),
    ];
    if i.mode != AgentMode::Plan {
        write.extend(i.shared_dir.iter().cloned());
    }
    write.extend(i.cli_home.iter().cloned());
    write.extend(i.cli_tmp.iter().cloned());

    let mut protect: Vec<PathBuf> = PROJECT_STATE
        .iter()
        .map(|f| under(&i.project_dir, f))
        .collect();
    protect.push(under(&i.session_dir, "credential.json"));
    protect.push(under(&i.session_dir, "settings"));

    let (net, unix_sockets) = match &i.fin {
        Some(FinEndpoint::Tcp { port }) => (
            Net::Open {
                loopback: vec![*port],
            },
            vec![],
        ),
        Some(FinEndpoint::UnixSocket { path: sock }) => {
            path("fin.path", sock)?;
            (Net::Open { loopback: vec![] }, vec![sock.clone()])
        }
        Some(FinEndpoint::Pipe) | None => (Net::Open { loopback: vec![] }, vec![]),
    };

    finish(SandboxPolicy {
        profile: Profile::Agent,
        write,
        read: ReadPolicy::Only(read),
        one_link,
        files,
        protect,
        deny_read: deny,
        unix_sockets,
        net,
        // The macOS allow-list, data from spike S9 B6 (plan 7C Task 8; empty elsewhere).
        mach: crate::data::mach(os, Profile::Agent),
        devices: headless_devices(os),
        limits: Limits::default(),
    })
}

/// The `agent` profile's `deny_read` before a CLI process's own home is lifted: server data,
/// the sensitive home paths of `os` and, for Claude Code, the project's `CLAUDE.md`,
/// `CLAUDE.local.md` and `.claude/`. Finisher's file-tool guard refuses exactly this list while a
/// session is unconfined (napi `sandboxAgentDenyRead`, owner decision 2026-11-15): one source.
pub fn agent_deny_read(os: Os, i: &AgentInput) -> Result<Vec<PathBuf>, PolicyError> {
    Ok(deny::paths_of(&deny_entries(os, i)?))
}

/// [`agent_deny_read`] with each path's kind of entry, each `(path, kind)` once (napi
/// `sandboxAgentDenyEntries`): the unconfined guard leaves the CLI-home rule only `CliHome`
/// entries, never a secret file or a sensitive path that lies in the CLI's home.
pub fn agent_deny_entries(
    os: Os,
    i: &AgentInput,
) -> Result<Vec<(PathBuf, DenySource)>, PolicyError> {
    let mut out: Vec<(PathBuf, DenySource)> = Vec::new();
    for d in deny_entries(os, i)? {
        let e = (d.path, d.source);
        if !out.contains(&e) {
            out.push(e);
        }
    }
    Ok(out)
}

/// The deny entries of `os` as written, nothing checked against this host nor resolved: a test
/// seam for another OS's list (a Windows list on a POSIX host), never a policy's.
#[cfg(feature = "test-hooks")]
pub fn agent_deny_entries_as_written(os: Os, i: &AgentInput) -> Vec<(PathBuf, DenySource)> {
    let mut out: Vec<(PathBuf, DenySource)> = Vec::new();
    for e in deny_sources(os, i) {
        if !out.contains(&e) {
            out.push(e);
        }
    }
    out
}

/// The deny entries of [`agent_deny_read`], each with its kind, as written and resolved: a
/// denied path that is a link (`~/.codex` to dotfiles elsewhere) is denied as its target too
/// (grants arrive resolved, and Landlock's enumeration and the containment checks compare paths
/// as written), and one whose end cannot be known refuses ([`deny::resolve`]).
fn deny_entries(os: Os, i: &AgentInput) -> Result<Vec<Deny>, PolicyError> {
    deny::expand(deny_sources(os, i))
}

/// The deny entries of `os` as written, each with its kind.
fn deny_sources(os: Os, i: &AgentInput) -> Vec<(PathBuf, DenySource)> {
    let own: Vec<PathBuf> = cli_homes(i.harness)
        .iter()
        .map(|f| under(&i.home, f))
        .collect();
    let mut deny = vec![(i.server_data.clone(), DenySource::ServerData)];
    deny.extend(sensitive_home(os, &i.home).into_iter().map(|p| {
        let kind = if own.contains(&p) {
            DenySource::CliHome
        } else {
            DenySource::Sensitive
        };
        (p, kind)
    }));
    // The secret files the user's environment names (`SOPS_AGE_KEY_FILE`, #189).
    deny.extend(
        i.secret_files
            .iter()
            .map(|p| (p.clone(), DenySource::SecretFile)),
    );
    if i.harness == Harness::ClaudeCode {
        deny.extend(
            CLAUDE_PROJECT_FILES
                .iter()
                .map(|f| (under(&i.project_dir, f), DenySource::ClaudeProject)),
        );
    }
    deny
}

/// The harness's own CLI reads (`data/<os>/toolchain-<harness>.txt`, plan 7D Task 14), as the
/// policy takes them. An entry that is not absolute on this host (a Linux list built for a
/// golden on Windows) or starts with a Windows variable (`%…%`, expanded by the broker's
/// caller) is left out; a Linux entry that is not on this host is skipped by the kernel layer
/// like any root.
fn harness_reads(os: Os, h: Harness) -> Vec<PathBuf> {
    crate::data::toolchain_harness(os, h)
        .into_iter()
        .filter(|e| !e.starts_with('%'))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .collect()
}

/// The CLI process's home (spec §8.6.3, plan 7D Task 19): checks `i.cli_home` and answers
/// `deny` without the denied paths inside one of its roots (`~/.claude`, `~/.claude.json`,
/// `~/.codex`), for this process alone. A root may not lie in server data, the project folder,
/// a library root or a denied path it does not lift, and may not be or hold the home, server
/// data, the project folder or a denied path it keeps: `deny_read` takes out only the listed
/// paths, so `~` or `~/.config` would hand the process everything beside them.
fn cli_home(i: &AgentInput, deny: Vec<Deny>) -> Result<Vec<Deny>, PolicyError> {
    if i.cli_home.is_empty() {
        return Ok(deny);
    }
    // A secret file is never lifted: inside the CLI's home it stays denied, carved out of it.
    // A denied path is lifted in both forms (a linked `~/.codex` and its target) or neither, and
    // a root is compared in both forms too.
    let mut roots: Vec<PathBuf> = i.cli_home.clone();
    for r in &i.cli_home {
        roots.push(deny::resolve(r).map_err(|e| PolicyError::input("cliHome", e.to_string()))?);
    }
    let (lifted, kept): (Vec<Deny>, Vec<Deny>) = deny.into_iter().partition(|d| {
        d.source != DenySource::SecretFile
            && !i.secret_files.contains(&d.path)
            && !i.secret_files.contains(&d.real)
            && roots
                .iter()
                .any(|r| d.path.starts_with(r) || d.real.starts_with(r))
    });
    // Only a CLI's own home is lifted, and only as a root itself: a root above a denied path,
    // or one reaching another entry's path (`~/.ssh`, or `~/.codex` linked to it), is refused.
    if let Some(d) = lifted.iter().find(|d| {
        !(roots.contains(&d.path) || roots.contains(&d.real)) || d.source != DenySource::CliHome
    }) {
        return Err(PolicyError::input(
            "cliHome",
            format!("a root holds the denied path {}", d.path.display()),
        ));
    }
    let kept_paths = deny::paths_of(&kept);
    let mut inside: Vec<PathBuf> = kept_paths.clone();
    inside.push(i.project_dir.clone());
    inside.extend(i.library_roots.iter().cloned());
    not_under("cliHome", &i.cli_home, &inside)?;
    let mut guarded: Vec<PathBuf> = kept_paths
        .iter()
        .filter(|d| !i.secret_files.contains(d))
        .cloned()
        .collect();
    guarded.extend([i.home.clone(), i.server_data.clone(), i.project_dir.clone()]);
    guarded.extend(i.library_roots.iter().cloned());
    not_over("cliHome", &i.cli_home, &guarded)?;
    Ok(kept)
}

#[cfg(test)]
mod tests {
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
}

#[cfg(test)]
#[path = "agent_install_tests.rs"]
mod install_tests;

#[cfg(test)]
#[path = "agent_codex_host_tests.rs"]
mod codex_host_tests;
