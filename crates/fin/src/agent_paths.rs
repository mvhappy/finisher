//! Client-side file arguments under an agent session's credential (sub-project 7 §5.6; plan
//! 7A Decision 14c). Some commands read a file named on the command line in `fin` itself, or
//! send its path to the server (`caption import --words`, `asset add`, a `batch` line's
//! `asset.add`, …). Under an agent credential every such argument is made absolute, its
//! symlinks resolved (case-folded on Windows and macOS), and it must lie under the session's
//! `workspace/<sessionId>/` or the project folder; anything else is `PATH_NOT_ALLOWED` (exit 7)
//! **before the file is opened**. Without an agent credential nothing changes.
//!
//! [`PATH_ARGS`] is the registry's `argKinds: path`: every argument of a command that names a
//! client-side file. A drift test checks it against the command line's value names, and the
//! built-in agent's `fin` tool reads it (`fin schema commands`) for the same check before it
//! spawns `fin`.

use std::path::{Component, Path, PathBuf};

use clap::ArgMatches;
use fin_core::CoreError;
use serde_json::json;

/// `(command, argument)`: the arguments that name a client-side file (`argKinds: path`). The
/// argument is the clap id (the field name).
pub const PATH_ARGS: &[(&str, &str)] = &[
    // 7G Task 4: the spec (`-`: stdin, no file).
    ("apply", "spec"),
    ("asset.add", "path"),
    ("asset.update", "path"),
    ("caption.import", "words"),
    ("caption.import", "srt"),
    // 6A-2: the folder the media worker writes the PNGs to (sent to the server as a path).
    ("look", "out"),
    ("project.create", "dir"),
    ("project.open", "dir"),
    ("project.recover", "import"),
    ("registry.add", "dir"),
    ("registry.add", "root"),
    // 6E Task 15: the export's destination (sent as given; the server joins a relative one to
    // the project folder and confines it again): see [`PROJECT_BASED`].
    ("render", "out"),
];

/// The [`PATH_ARGS`] that are sent as given and that the server resolves against the project
/// folder, not `fin`'s working directory: a relative value is checked from the project folder
/// (the runtime's `FIN_PROJECT_DIR`), the base the server uses. Every other path argument is
/// resolved here against the working directory (`look --out` is sent absolute), so it is
/// checked from there.
pub const PROJECT_BASED: &[(&str, &str)] = &[("render", "out")];

/// The [`PATH_ARGS`] for which `-` is stdin, not a file.
pub const STDIN_ARGS: &[(&str, &str)] = &[("apply", "spec")];

fn project_based(command: &str, arg: &str) -> bool {
    PROJECT_BASED
        .iter()
        .any(|(c, a)| *c == command && *a == arg)
}

/// The path arguments of `command`.
pub fn path_args(command: &str) -> impl Iterator<Item = &'static str> + '_ {
    PATH_ARGS
        .iter()
        .filter(move |(c, _)| *c == command)
        .map(|(_, a)| *a)
}

/// Whether paths compare case-insensitively here (Windows; macOS volumes are by default).
const FOLD: bool = cfg!(any(windows, target_os = "macos"));

/// `path` with its symlinks resolved: the deepest existing ancestor canonicalised, the rest (which
/// does not exist, so holds no link) appended. Never opens the file.
fn real(path: &Path) -> PathBuf {
    let abs = crate::paths::resolve(path);
    let mut existing = abs.as_path();
    let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
    loop {
        if let Ok(r) = std::fs::canonicalize(existing) {
            let mut out = strip_verbatim(r);
            for part in rest.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                existing = parent;
            }
            _ => return abs,
        }
    }
}

fn strip_verbatim(p: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        let text = p.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p
}

fn parts(p: &Path, fold: bool) -> Vec<String> {
    p.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let s = c.as_os_str().to_string_lossy().into_owned();
            if fold { s.to_lowercase() } else { s }
        })
        .collect()
}

fn under(path: &Path, root: &Path, fold: bool) -> bool {
    let (p, r) = (parts(path, fold), parts(root, fold));
    p.len() >= r.len() && p[..r.len()] == r[..]
}

pub fn not_allowed(given: &str, reason: &str) -> CoreError {
    CoreError::new(
        "PATH_NOT_ALLOWED",
        format!(
            "{given}: an agent session reads files in its workspace or the project folder only"
        ),
    )
    .with_details(json!({ "path": given, "reason": reason }))
    .with_fix(
        "copy or write the file into the session's workspace (the working directory) first, \
         then name it by a path inside it",
    )
}

/// The real path of `path` when it lies under `workspace` or `project` (both resolved the
/// same way); `PATH_NOT_ALLOWED` otherwise. Nothing is opened.
pub fn confine(path: &Path, workspace: &Path, project: &Path) -> Result<PathBuf, CoreError> {
    confine_with(path, &[workspace, project], FOLD)
}

pub(crate) fn confine_with(path: &Path, roots: &[&Path], fold: bool) -> Result<PathBuf, CoreError> {
    let given = path.display().to_string();
    if path.as_os_str().is_empty() {
        return Err(not_allowed(&given, "empty"));
    }
    let r = real(path);
    if roots.iter().any(|root| under(&r, &real(root), fold)) {
        Ok(r)
    } else {
        Err(not_allowed(&given, "outside"))
    }
}

/// The variable the runtime sets to the session's project folder (`finisherd`, never the
/// model): under an agent credential it is the only project folder `fin` trusts.
pub const PROJECT_DIR_ENV: &str = "FIN_PROJECT_DIR";

/// The session's project folder as the runtime gave it (`FIN_PROJECT_DIR`, absolute), its links
/// resolved; `None` when unset, empty or relative.
pub fn session_project_dir() -> Option<PathBuf> {
    let v = std::env::var_os(PROJECT_DIR_ENV).filter(|v| !v.is_empty())?;
    let p = Path::new(&v);
    p.is_absolute().then(|| real(p))
}

/// Under an agent credential, `--project` must name the session's own project folder (the
/// runtime's `FIN_PROJECT_DIR`, compared after resolving links); anything else is
/// `PROJECT_NOT_FOUND`. The model cannot widen what `fin` reads by naming another root.
pub fn check_project(explicit: Option<&Path>) -> Result<(), CoreError> {
    let Some(given) = explicit else {
        return Ok(());
    };
    if !crate::agent_session::active() {
        return Ok(());
    }
    let same = session_project_dir().is_some_and(|dir| {
        let g = real(&crate::paths::expand_home(given));
        parts(&g, FOLD) == parts(&dir, FOLD)
    });
    if same {
        return Ok(());
    }
    Err(CoreError::new(
        "PROJECT_NOT_FOUND",
        "this agent session works on its own project only",
    )
    .with_details(json!({ "dir": given.display().to_string() }))
    .with_fix("run fin from the session's workspace, without --project"))
}

/// The roots of this run under an agent credential: the session's workspace and its project
/// folder, both from the runtime (`FIN_PROJECT_DIR`), never from `--project` or the working
/// directory. `None` without an agent credential.
pub fn roots(project: Option<&Path>) -> Result<Option<(PathBuf, PathBuf)>, CoreError> {
    #[cfg(test)]
    if let Some(r) = TEST_ROOTS.with(|r| r.borrow().clone()) {
        return Ok(Some(r));
    }
    let Some(session) = crate::agent_session::session_id() else {
        return Ok(None);
    };
    check_project(project)?;
    let Some(dir) = session_project_dir() else {
        // No project folder from the runtime: nothing is readable (fail closed).
        return Err(not_allowed(".", "noProject"));
    };
    names_the_sessions_project(&dir)?;
    let workspace = dir.join("workspace").join(&session);
    Ok(Some((workspace, dir)))
}

/// `FIN_PROJECT_DIR` is the runtime's word, but a harness that is not the built-in one (a CLI
/// agent in 7D/7E) sets its own environment: so the folder is also checked against the session's
/// project, as the server knows it (`agent.self`, once per run): its `finisher.project.json` must
/// name that project, else nothing is readable (`PATH_NOT_ALLOWED`, `projectMismatch`). A
/// credential that is not a session's (one the owner minted by hand) has no project to compare.
fn names_the_sessions_project(dir: &Path) -> Result<(), CoreError> {
    let backend = crate::backend::select(None)?;
    let Some(session) = crate::agent_session::session_state(backend.as_ref())? else {
        return Ok(());
    };
    match crate::agent_session::folder_project_id(dir) {
        Some(id) if id == session.project_id => Ok(()),
        _ => Err(not_allowed(".", "projectMismatch")),
    }
}

/// Confines `path` when this run has an agent credential; nothing otherwise.
pub fn check(path: &str, project: Option<&Path>) -> Result<(), CoreError> {
    if let Some((workspace, dir)) = roots(project)? {
        confine(
            &crate::paths::expand_home(Path::new(path)),
            &workspace,
            &dir,
        )?;
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// Unit tests: `(workspace, project folder)` as an agent session's credential would give
    /// them (this thread only; the process environment stays a person's).
    pub static TEST_ROOTS: std::cell::RefCell<Option<(PathBuf, PathBuf)>> =
        const { std::cell::RefCell::new(None) };
}

/// Every [`PATH_ARGS`] value of the parsed command, confined (an agent credential only).
pub fn check_matches(
    matches: &ArgMatches,
    command: Option<&str>,
    project: Option<&Path>,
) -> Result<(), CoreError> {
    let Some(command) = command else {
        return Ok(());
    };
    let mut names = path_args(command).peekable();
    if names.peek().is_none() {
        return Ok(());
    }
    let Some((workspace, dir)) = roots(project)? else {
        return Ok(());
    };
    let mut leaf = matches;
    while let Some((_, sub)) = leaf.subcommand() {
        leaf = sub;
    }
    for name in names {
        let Ok(Some(values)) = leaf.try_get_raw(name) else {
            continue;
        };
        for v in values {
            if v == "-" && STDIN_ARGS.contains(&(command, name)) {
                continue;
            }
            let p = crate::paths::expand_home(Path::new(v));
            let p = if p.is_relative() && project_based(command, name) {
                dir.join(p)
            } else {
                p
            };
            confine(&p, &workspace, &dir)?;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "agent_paths_tests.rs"]
mod tests;
