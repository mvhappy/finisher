//! `SandboxSpawner` (plan 7C Decisions 3–5, Task 7): the job host's [`Spawner`] that applies
//! the `worker` and `plugin` profiles. Each request's grants become the profile's input
//! ([`grants`]); the policy is built and validated in `prepare`, on the host's spawn thread.
//!
//! - `worker`: the self-sandbox request (`FIN_SELF_SANDBOX {profile: "worker", args:
//!   WorkerInput}`), applied by `fin-workers` before `hello`, and one active process.
//! - `plugin` (Linux): the Landlock ruleset and the seccomp filter are built in `prepare`; the
//!   child's `pre_exec` steps are `RLIMIT_NOFILE`, `PR_SET_NO_NEW_PRIVS`,
//!   `landlock_restrict_self` on the prepared descriptor and `seccomp` with the prepared
//!   programs, raw calls that allocate nothing.
//!   macOS: the program is rewritten to `sandbox-exec -p <profile>` (Task 8).
//! - Windows ([`windows`]): both profiles are created by the host in their AppContainer (the
//!   security-capabilities attribute and a private desktop); the worker keeps its self-sandbox
//!   request, which checks the token.
//!
//! Which profiles apply is decided once, at construction ([`decide`], Decision 5): a profile
//! not ready on this OS passes through as [`fin_jobhost::Unsandboxed`] did.

pub mod grants;
#[cfg(windows)]
pub mod windows;

use std::path::{Path, PathBuf};

use fin_jobhost::spawner::{
    PlatformCommand, Profile as HostProfile, ProfileCaps, ProfileState, SelfSandbox, SpawnError,
    SpawnRequest, Spawner,
};

use crate::policy::{Os, Profile};
use crate::status::{Mechanism, mechanism, ready};

/// The largest `FIN_SELF_SANDBOX` value: below Linux's 128 KiB per environment string.
pub const MAX_SELF_SANDBOX: usize = 120 * 1024;

/// What the spawner does for one profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Confine every process of the profile.
    Apply,
    /// Run as before 7C (not ready on this OS, or Landlock off: F2).
    Pass,
    /// Refuse every spawn: the profile is ready, the host lacks `need`.
    Refuse(String),
}

impl Decision {
    fn state(&self) -> ProfileState {
        match self {
            Decision::Apply => ProfileState::Enforced,
            Decision::Pass => ProfileState::Disabled,
            Decision::Refuse(_) => ProfileState::Unavailable,
        }
    }
}

/// Decision 5: a profile not in `ready` for this OS passes through; a ready one is applied
/// where the mechanism is enforced, passes where it is disabled, and is refused where it is
/// unavailable.
pub fn decide(profile: Profile, m: &Mechanism, ready: &[(Profile, Os)]) -> Decision {
    if !ready.contains(&(profile, Os::current())) {
        return Decision::Pass;
    }
    match m {
        Mechanism::Enforced { .. } => Decision::Apply,
        Mechanism::Disabled { .. } => Decision::Pass,
        Mechanism::Unavailable { need } => Decision::Refuse(need.clone()),
    }
}

/// Whether the `plugin` profile is applied on this host: what [`SandboxSpawner::new`] decides
/// and `caps().profiles.plugin` reports (`fin-registry`'s `thirdPartyCode {confined}`).
pub fn plugin_confined() -> bool {
    decide(Profile::Plugin, &mechanism(), &ready()) == Decision::Apply
}

/// A spawn whose profile passes: as before 7C, except a helper that runs confined only
/// ([`grants::needs_confinement`]).
fn pass(req: &SpawnRequest, profile: Profile) -> Result<(), SpawnError> {
    match grants::needs_confinement(req) {
        Some(why) => Err(SpawnError(format!(
            "SANDBOX_UNAVAILABLE: the {} profile is not applied on this host: {why}",
            profile_name(profile)
        ))),
        None => Ok(()),
    }
}

/// The job host's sandbox spawner.
#[derive(Debug, Clone)]
pub struct SandboxSpawner {
    server_data: Option<PathBuf>,
    home: Option<PathBuf>,
    worker: Decision,
    plugin: Decision,
    /// The server's own executable (finisherd's Node or Electron): a `node` plugin's program,
    /// granted to the shared toolchain capability on Windows (#454).
    runtime: Option<PathBuf>,
    #[cfg(windows)]
    desktops: std::sync::Arc<windows::Desktops>,
}

impl SandboxSpawner {
    /// Decides each profile from this host's mechanism and `READY`; `server_data` places the
    /// grants (without it, an applied profile refuses every spawn).
    pub fn new(server_data: Option<PathBuf>) -> Self {
        let m = mechanism();
        let ready = ready();
        Self::with(
            server_data,
            home_dir(),
            decide(Profile::Worker, &m, &ready),
            decide(Profile::Plugin, &m, &ready),
        )
    }

    /// Fixed decisions (tests).
    pub fn with(
        server_data: Option<PathBuf>,
        home: Option<PathBuf>,
        worker: Decision,
        plugin: Decision,
    ) -> Self {
        Self {
            server_data,
            home,
            worker,
            plugin,
            runtime: std::env::current_exe().ok(),
            #[cfg(windows)]
            desktops: Default::default(),
        }
    }

    /// The server's runtime binary, in place of this process's executable (tests).
    pub fn with_runtime(mut self, runtime: Option<PathBuf>) -> Self {
        self.runtime = runtime;
        self
    }

    /// The ACL broker's grants `req` needs on Windows (plan 7C Decision 18; the Windows side
    /// of Task 12), its program resolved to `program` ([`crate::windows::job_grants`]): none
    /// where its profile passes, the refusal [`Spawner::prepare`] would give where it cannot
    /// be placed. Pure, so every OS answers; `finisherd` grants them before the spawn where
    /// the broker is active (Windows) and revokes the process's own ones at its exit.
    pub fn acl_grants(
        &self,
        req: &SpawnRequest,
        program: &Path,
    ) -> Result<Vec<crate::windows::grants::AclGrant>, SpawnError> {
        let (profile, decision) = match req.profile {
            HostProfile::Worker => (Profile::Worker, &self.worker),
            HostProfile::Plugin => (Profile::Plugin, &self.plugin),
        };
        match decision {
            Decision::Pass => return pass(req, profile).map(|()| vec![]),
            Decision::Refuse(need) => {
                return Err(SpawnError(format!(
                    "SANDBOX_UNAVAILABLE: the {} profile needs {need}",
                    profile_name(profile)
                )));
            }
            Decision::Apply => {}
        }
        let fail = |e: String| {
            SpawnError(format!(
                "SANDBOX_UNAVAILABLE: the {} profile: {e}",
                profile_name(profile)
            ))
        };
        let server_data = self.server_data()?;
        match profile {
            Profile::Worker => {
                let input = grants::worker_input(req, server_data).map_err(fail)?;
                crate::windows::job_grants::worker(&input, &req.family, program).map_err(fail)
            }
            _ => {
                let home = self.home.as_deref().ok_or_else(|| fail("no HOME".into()))?;
                let input =
                    grants::plugin_input(req, server_data, home, &plugin_system()).map_err(fail)?;
                // Before any grant is computed, as `prepare` checks before the spawn.
                crate::profile::dev_package_check(
                    crate::policy::Os::current(),
                    &input.store_dir,
                    server_data,
                    home,
                )
                .map_err(|e| fail(e.to_string()))?;
                crate::windows::job_grants::plugin(&input, program, self.runtime.as_deref())
                    .map_err(fail)
            }
        }
    }

    fn server_data(&self) -> Result<&Path, SpawnError> {
        self.server_data
            .as_deref()
            .ok_or_else(|| SpawnError("the sandbox spawner has no server data directory".into()))
    }
}

/// The worker builds its policy with the same test hook as this spawner (#850): its own
/// environment is explicit, so the hook's value (or its absence) is passed on.
#[cfg(feature = "test-hooks")]
fn pass_test_write(
    env: &mut Vec<(std::ffi::OsString, std::ffi::OsString)>,
    value: Option<std::ffi::OsString>,
) {
    let k = crate::profile::TEST_WORKER_WRITE_ENV;
    env.retain(|(name, _)| name != k);
    if let Some(v) = value {
        env.push((k.into(), v));
    }
}

impl Spawner for SandboxSpawner {
    fn name(&self) -> &'static str {
        "fin-sandbox"
    }

    fn sandboxed(&self) -> bool {
        self.worker == Decision::Apply && self.plugin == Decision::Apply
    }

    fn profiles(&self) -> ProfileCaps {
        ProfileCaps {
            worker: self.worker.state(),
            plugin: self.plugin.state(),
        }
    }

    /// Where the `worker` profile confines a warm worker to the job visiting it (Decision 19):
    /// on Linux and macOS by a restriction made once at start that names paths (Landlock,
    /// Seatbelt: its own `jobs/`, where each job's directory is moved for its attempt; both judge
    /// the path at each access, so no grant changes while it runs, #189); on Windows by the ACL
    /// broker, which `finisherd` asks to grant each visiting job's directory to the worker's
    /// capability for the attempt ([`crate::windows::job_grants::visit`]: a moved directory
    /// keeps its own access).
    fn per_job_grants(&self) -> bool {
        self.worker == Decision::Apply
    }

    fn prepare(&self, req: &SpawnRequest, cmd: &mut PlatformCommand) -> Result<(), SpawnError> {
        let (profile, decision) = match req.profile {
            HostProfile::Worker => (Profile::Worker, &self.worker),
            HostProfile::Plugin => (Profile::Plugin, &self.plugin),
        };
        // The package marker is the spawner's, never the plugin's, whatever the decision
        // (sp8b Task 16, decision G).
        if req.profile == HostProfile::Plugin {
            cmd.env.retain(|(k, _)| k != grants::PACKAGE_ENV);
        }
        match decision {
            Decision::Pass => return pass(req, profile),
            Decision::Refuse(need) => {
                return Err(SpawnError(format!(
                    "SANDBOX_UNAVAILABLE: the {} profile needs {need}",
                    profile_name(profile)
                )));
            }
            Decision::Apply => {}
        }
        let fail = |e: String| {
            SpawnError(format!(
                "SANDBOX_UNAVAILABLE: the {} profile: {e}",
                profile_name(profile)
            ))
        };
        let server_data = self.server_data()?;
        match profile {
            Profile::Worker => {
                let input = grants::worker_input(req, server_data).map_err(fail)?;
                crate::profile::worker(&input).map_err(|e| fail(e.to_string()))?;
                #[cfg(windows)]
                let family = req.family.clone();
                let req = SelfSandbox {
                    profile: "worker".into(),
                    args: serde_json::to_value(&input).map_err(|e| fail(e.to_string()))?,
                };
                // It travels as one environment string, which Linux caps (`MAX_ARG_STRLEN`):
                // refuse clearly rather than fail `execve` with `E2BIG`.
                let len = serde_json::to_string(&req).map_or(usize::MAX, |j| j.len());
                if len > MAX_SELF_SANDBOX {
                    return Err(fail(format!(
                        "the worker input is {len} bytes, over {MAX_SELF_SANDBOX} (too many paths granted one by one)"
                    )));
                }
                #[cfg(windows)]
                {
                    let plan = crate::windows::plan::worker(&input, &family).map_err(fail)?;
                    windows::contain(&plan, &self.desktops, cmd).map_err(fail)?;
                }
                cmd.self_sandbox = Some(req);
                cmd.job_limits.active_processes = Some(1);
                #[cfg(feature = "test-hooks")]
                pass_test_write(
                    &mut cmd.env,
                    std::env::var_os(crate::profile::TEST_WORKER_WRITE_ENV),
                );
                Ok(())
            }
            _ => {
                let home = self.home.as_deref().ok_or_else(|| fail("no HOME".into()))?;
                let input =
                    grants::plugin_input(req, server_data, home, &plugin_system()).map_err(fail)?;
                let policy = crate::profile::plugin(&input).map_err(|e| fail(e.to_string()))?;
                crate::profile::dev_package_check(
                    crate::policy::Os::current(),
                    &input.store_dir,
                    server_data,
                    home,
                )
                .map_err(|e| fail(e.to_string()))?;
                // Processes: the leaf's limit where it is enforced (`caps().leafLimits`);
                // memory stays the group's limit of 5C (Decision 4a).
                cmd.job_limits.active_processes = policy.limits.processes;
                #[cfg(windows)]
                {
                    let plan = crate::windows::plan::plugin(&input).map_err(fail)?;
                    windows::contain(&plan, &self.desktops, cmd).map_err(fail)
                }
                #[cfg(not(windows))]
                plugin_steps(&policy, cmd).map_err(fail)
            }
        }
    }
}

/// The `plugin` profile's system read roots on this host (plan 7C Task 16, decision A).
fn plugin_system() -> Vec<PathBuf> {
    crate::data::plugin_system_resolved(crate::policy::Os::current())
}

fn profile_name(p: Profile) -> &'static str {
    match p {
        Profile::Agent => "agent",
        Profile::Hook => "hook",
        Profile::Worker => "worker",
        Profile::Plugin => "plugin",
    }
}

/// Adds the `plugin` profile's child-side steps (Linux).
#[cfg(target_os = "linux")]
fn plugin_steps(policy: &crate::SandboxPolicy, cmd: &mut PlatformCommand) -> Result<(), String> {
    use std::os::fd::{AsRawFd, OwnedFd};

    let abi = crate::linux::landlock::query()
        .abi()
        .map_err(|e| e.to_string())?;
    let filters =
        crate::linux::seccomp::filters(policy.profile, &policy.net).map_err(|e| e.to_string())?;
    let rs = crate::linux::landlock::ruleset(policy, abi).map_err(|e| e.to_string())?;
    let fd: Option<OwnedFd> = rs.into();
    let fd = fd.ok_or("the Landlock ruleset has no descriptor")?;
    let nofile = policy.limits.open_files.map(libc::rlim_t::from);
    cmd.pre_exec.push(Box::new(move || {
        // SAFETY: raw, async-signal-safe calls on data prepared before the fork; nothing is
        // allocated. The descriptor is close-on-exec, so it ends at `exec`.
        unsafe {
            if let Some(n) = nofile {
                let mut r: libc::rlimit = std::mem::zeroed();
                if libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                let n = n.min(r.rlim_max);
                let r = libc::rlimit {
                    rlim_cur: n,
                    rlim_max: n,
                };
                if libc::setrlimit(libc::RLIMIT_NOFILE, &r) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::syscall(libc::SYS_landlock_restrict_self, fd.as_raw_fd(), 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        // The child has one thread: the calling thread's filter is the process's.
        filters.install()
    }));
    Ok(())
}

/// The host process's home directory (`HOME`; on Windows `USERPROFILE`), with its links
/// resolved on Unix: the grants are canonical, so the profile's home denials must be too (a
/// `HOME` reached through a link would otherwise let a `@dev` folder in its `Documents` pass).
pub fn home_dir() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = PathBuf::from(std::env::var_os(var)?);
    #[cfg(unix)]
    let home = std::fs::canonicalize(&home).unwrap_or(home);
    Some(home)
}

/// macOS: the program is rewritten to `sandbox-exec -p <profile> -D… -- <program> <args…>`
/// (the host starts children with `posix_spawn`, so there is no child-side step). The profile
/// carries a fresh Seatbelt mark, which the host's group kill sweeps (Decision 3, macOS
/// amendment). `posix_spawn` has no resource-limit attribute either, so where the policy has
/// an open-files limit `/bin/sh` sets it (soft and hard, never above the host's own hard
/// limit) and `exec`s `sandbox-exec` through `/usr/bin/env`, which removes what the shell adds
/// to the environment (or restores the request's value): `/bin/sh -c 'ulimit -n "$0" && exec
/// "$@"' <n> /usr/bin/env -u PWD … /usr/bin/sandbox-exec …` (invoked as `sh`, it reads no
/// startup file).
#[cfg(target_os = "macos")]
fn plugin_steps(policy: &crate::SandboxPolicy, cmd: &mut PlatformCommand) -> Result<(), String> {
    let mark = fin_jobhost::seatbelt_mark::new_mark().map_err(|e| format!("getentropy: {e}"))?;
    let (program, args) =
        crate::macos::apply::plugin_command(policy, &cmd.program, &cmd.args, &mark)
            .map_err(|e| e.to_string())?;
    // Test builds: the wrapper also opens the session's guard file as descriptor 9 (every
    // sweep of a test build requires it, `fin_jobhost::seatbelt_mark`) and always runs.
    #[cfg(feature = "test-hooks")]
    let guard = {
        fin_jobhost::seatbelt_mark::make_guard(&mark).map_err(|e| format!("test guard: {e}"))?;
        Some(fin_jobhost::seatbelt_mark::guard_path(&mark))
    };
    #[cfg(not(feature = "test-hooks"))]
    let guard: Option<PathBuf> = None;
    cmd.seatbelt_mark = Some(mark);
    let limit = match policy.limits.open_files {
        Some(n) => {
            // SAFETY: plain data, written by getrlimit before use.
            let mut r: libc::rlimit = unsafe { std::mem::zeroed() };
            // SAFETY: a valid out pointer.
            if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) } != 0 {
                return Err(format!("getrlimit: {}", std::io::Error::last_os_error()));
            }
            Some(libc::rlim_t::from(n).min(r.rlim_max))
        }
        None => None,
    };
    if limit.is_none() && guard.is_none() {
        cmd.program = program;
        cmd.args = args;
        return Ok(());
    }
    // `$0` is the limit (or `-`), then the guard where there is one, then the command.
    let mut script = String::new();
    if guard.is_some() {
        script.push_str("exec 9<\"$1\" && shift && ");
    }
    if limit.is_some() {
        script.push_str("ulimit -n \"$0\" && ");
    }
    script.push_str("exec \"$@\"");
    let mut wrapped: Vec<std::ffi::OsString> = vec![
        "-c".into(),
        script.into(),
        limit.map_or("-".into(), |n| n.to_string()).into(),
    ];
    wrapped.extend(guard.map(PathBuf::into_os_string));
    // The shell exports `PWD`, `OLDPWD`, `SHLVL` and `_` to what it `exec`s: `env` takes them
    // out again, or sets them back to the request's own value where it names one, so the
    // plugin's environment stays the request's (plan 7C Task 16, macOS run and its review).
    wrapped.push(ENV.into());
    let given = |name: &str| cmd.env.iter().find(|(k, _)| k == name);
    for name in SHELL_ADDS.iter().filter(|n| given(n).is_none()) {
        wrapped.extend(["-u".into(), (*name).into()]);
    }
    for (k, v) in SHELL_ADDS.iter().filter_map(|n| given(n)) {
        let mut kv = k.clone();
        kv.push("=");
        kv.push(v);
        wrapped.push(kv);
    }
    wrapped.push(program.into_os_string());
    wrapped.extend(args);
    cmd.program = PathBuf::from(SHELL);
    cmd.args = wrapped;
    Ok(())
}

/// The shell that sets a macOS plugin's open-files limit.
#[cfg(target_os = "macos")]
const SHELL: &str = "/bin/sh";
/// What [`SHELL`] adds to the environment of what it `exec`s.
#[cfg(target_os = "macos")]
const SHELL_ADDS: &[&str] = &["PWD", "OLDPWD", "SHLVL", "_"];
/// Puts the request's environment back after [`SHELL`] (a system binary, outside the sandbox).
#[cfg(target_os = "macos")]
const ENV: &str = "/usr/bin/env";

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn plugin_steps(_policy: &crate::SandboxPolicy, _cmd: &mut PlatformCommand) -> Result<(), String> {
    Err(format!(
        "the plugin profile is not implemented on {:?} yet",
        Os::current()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::DisabledReason;

    #[cfg(feature = "test-hooks")]
    #[test]
    fn the_test_write_hook_reaches_the_worker_once() {
        let k = crate::profile::TEST_WORKER_WRITE_ENV;
        let mut env = vec![("PATH".into(), "/bin".into()), (k.into(), "/stale".into())];
        pass_test_write(&mut env, Some("/tmp/e2e/log".into()));
        let mine = |env: &Vec<(std::ffi::OsString, std::ffi::OsString)>| {
            env.iter()
                .filter(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(mine(&env), ["/tmp/e2e/log"]);
        // Unset here: a value the request carried is not the spawner's, so it goes.
        pass_test_write(&mut env, None);
        assert!(mine(&env).is_empty());
        assert_eq!(env.len(), 1);
    }

    #[test]
    fn decide_follows_decision_5() {
        let on = Mechanism::Enforced { detail: "x".into() };
        let off = Mechanism::Disabled {
            reason: DisabledReason::LandlockDisabled,
        };
        let none = Mechanism::Unavailable { need: "k".into() };
        let ready = [(Profile::Worker, Os::current())];
        assert_eq!(decide(Profile::Worker, &on, &ready), Decision::Apply);
        assert_eq!(decide(Profile::Worker, &off, &ready), Decision::Pass);
        assert_eq!(
            decide(Profile::Worker, &none, &ready),
            Decision::Refuse("k".into())
        );
        // Not ready: as before 7C, whatever the mechanism.
        for m in [&on, &off, &none] {
            assert_eq!(decide(Profile::Plugin, m, &ready), Decision::Pass);
        }
    }

    #[test]
    fn sandboxed_only_when_every_profile_is_applied() {
        let s = |w, p| SandboxSpawner::with(None, None, w, p);
        assert!(s(Decision::Apply, Decision::Apply).sandboxed());
        assert!(!s(Decision::Apply, Decision::Pass).sandboxed());
        assert!(!s(Decision::Pass, Decision::Apply).sandboxed());
        let caps = s(Decision::Apply, Decision::Refuse("k".into())).profiles();
        assert_eq!(caps.worker, ProfileState::Enforced);
        assert_eq!(caps.plugin, ProfileState::Unavailable);
        assert_eq!(s(Decision::Pass, Decision::Pass).name(), "fin-sandbox");
    }
}
