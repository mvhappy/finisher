//! `fin-sandbox-exec --policy-fd <n> -- <program> [args…]`: confines a program `finisherd` starts
//! itself (an agent harness, a hook command): on Linux and macOS it forks it and stays its
//! parent, the session's reaper (`fin_sandbox::linux::reaper`, `fin_sandbox::macos::reaper`);
//! on Windows it runs it in its container. See `fin_sandbox::launch`.

use std::fs::File;
use std::io::{Read, Write};
use std::sync::Mutex;

use fin_sandbox::launch::{
    self, EXIT_CANNOT_EXEC, EXIT_NOT_FOUND, EXIT_UNAVAILABLE, EXIT_USAGE, MAX_REQUEST,
};
use fin_sandbox::policy::Profile;
use fin_sandbox::status::{DisabledReason, Mechanism, mechanism};

/// The request descriptor, kept after reading it (marked close-on-exec with the rest): one of
/// the launcher's own failures is also written back on it, so the parent can tell the
/// launcher's exit 78 from the program's (a socketpair; on a plain pipe the write fails and is
/// ignored). End of file with nothing written means the program was started.
static REPORT: Mutex<Option<File>> = Mutex::new(None);

fn fail(exit: i32, code: &str, profile: Option<Profile>, need: &str) -> ! {
    let line = launch::failure_line(code, profile, need);
    eprintln!("{line}");
    if let Ok(mut held) = REPORT.lock()
        && let Some(f) = held.as_mut()
    {
        let _ = writeln!(f, "{line}");
    }
    std::process::exit(exit)
}

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let args = match launch::parse_command(&args) {
        Ok(launch::Command::Launch(a)) => a,
        Ok(launch::Command::Probe) => {
            let probe = fin_sandbox::LauncherProbe {
                namespaces: os::namespaces(),
            };
            println!("{}", serde_json::to_string(&probe).expect("serialisable"));
            std::process::exit(0)
        }
        Ok(launch::Command::Network(op)) => std::process::exit(
            launch::network(op).unwrap_or_else(|e| fail(EXIT_USAGE, "USAGE", None, &e)),
        ),
        Ok(launch::Command::Restricted(argv)) => restricted(&argv),
        Err(e) => fail(EXIT_USAGE, "USAGE", None, &e),
    };
    if let Some(v) = launch::refused_env(|v| std::env::var_os(v).is_some()) {
        fail(
            EXIT_USAGE,
            "USAGE",
            None,
            &format!("{v} is set: the request comes only through --policy-fd"),
        );
    }
    let bytes = read_fd(args.policy_fd)
        .unwrap_or_else(|e| fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", None, &e));
    let (req, policy) = launch::read_request(&bytes)
        .unwrap_or_else(|e| fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", None, &e));
    let profile = Some(req.profile());
    // Before the restriction (Landlock does not reach descriptors opened before it), in every
    // mode: the program inherits its standard streams and nothing else.
    if let Err(e) = os::cloexec_from_3() {
        fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &e);
    }
    let confine = match mechanism() {
        Mechanism::Disabled {
            reason: DisabledReason::LandlockDisabled,
        } => false,
        Mechanism::Disabled { reason } => fail(
            EXIT_UNAVAILABLE,
            "SANDBOX_UNAVAILABLE",
            profile,
            &format!("a launcher sandbox on this OS ({reason:?})"),
        ),
        Mechanism::Unavailable { need } => {
            fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &need)
        }
        Mechanism::Enforced { .. } => true,
    };
    // Linux and macOS: the launcher stays the parent and reaps the session (Decision 3 as
    // amended); the program is confined in the forked child.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        #[cfg(target_os = "linux")]
        use fin_sandbox::linux::reaper;
        #[cfg(target_os = "macos")]
        use fin_sandbox::macos::reaper;
        // SAFETY: getpid has no failure mode.
        let launcher = unsafe { libc::getpid() };
        let prepared = reaper::prepare()
            .unwrap_or_else(|e| fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &e));
        // SAFETY: the launcher has one thread, so the child may run any code before `exec`.
        match unsafe { libc::fork() } {
            -1 => {
                let e = std::io::Error::last_os_error();
                prepared.abandon();
                fail(
                    EXIT_UNAVAILABLE,
                    "SANDBOX_UNAVAILABLE",
                    profile,
                    &format!("fork: {e}"),
                )
            }
            0 => {
                if let Err(e) = prepared.in_child() {
                    fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &e);
                }
                #[cfg(target_os = "linux")]
                let mark = None;
                #[cfg(target_os = "macos")]
                let mark = Some(prepared.mark());
                let session = Session {
                    launcher: Some(launcher),
                    mark,
                };
                start(&args, &policy, &req, confine, profile, session)
            }
            child => {
                // The program holds the request descriptor and the streams; the launcher
                // keeps none of them open.
                if let Ok(mut held) = REPORT.lock() {
                    held.take();
                }
                os::streams_to_null();
                prepared.supervise(child)
            }
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    start(&args, &policy, &req, confine, profile, Session::default())
}

/// What the program's start needs from the launcher's reaper: its pid (Linux: the program
/// dies with it) and the session's mark (macOS: the profile carries it).
#[derive(Default)]
struct Session<'a> {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    launcher: Option<i32>,
    mark: Option<&'a str>,
}

/// Confines the calling process where `confine` (on macOS, marks it either way), then `exec`s
/// the program; never returns.
fn start(
    args: &launch::Args,
    policy: &fin_sandbox::SandboxPolicy,
    req: &launch::LaunchRequest,
    confine: bool,
    profile: Option<Profile>,
    session: Session<'_>,
) -> ! {
    let mark = session.mark;
    // Test builds: the program holds its session's guard file open, which every sweep of a
    // test build requires (`fin_jobhost::seatbelt_mark`); opened before the sandbox, and kept
    // across `exec` by every descendant.
    #[cfg(all(target_os = "macos", feature = "test-hooks"))]
    if let Some(m) = mark {
        let guard = fin_jobhost::seatbelt_mark::guard_path(m);
        match std::fs::File::open(&guard) {
            // Not close-on-exec: `File::open` sets it, so it is cleared.
            Ok(f) => {
                use std::os::fd::IntoRawFd;
                let fd = f.into_raw_fd();
                // SAFETY: a flag on our own descriptor, which stays open for the program.
                unsafe { libc::fcntl(fd, libc::F_SETFD, 0) };
            }
            Err(e) => fail(
                EXIT_UNAVAILABLE,
                "SANDBOX_UNAVAILABLE",
                profile,
                &format!("the test guard {}: {e}", guard.display()),
            ),
        }
    }
    if confine {
        // Unix sockets hidden first (Decision 26): the mounts need the capabilities the
        // namespace gives, which Landlock then keeps the program from using.
        if let Err(e) = os::hide_sockets(policy, req.home()) {
            fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &e);
        }
        if let Err(e) = os::apply(policy, mark) {
            fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &e);
        }
    } else if let Some(m) = mark {
        #[cfg(target_os = "macos")]
        if let Err(e) = fin_sandbox::macos::apply::mark_only(m) {
            fail(
                EXIT_UNAVAILABLE,
                "SANDBOX_UNAVAILABLE",
                profile,
                &e.to_string(),
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = m;
    }
    #[cfg(target_os = "linux")]
    if let Some(Err(e)) = session
        .launcher
        .map(fin_sandbox::linux::reaper::die_with_launcher)
    {
        fail(EXIT_UNAVAILABLE, "SANDBOX_UNAVAILABLE", profile, &e);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = session;
    let e = os::exec(req, policy, confine, &args.argv);
    let exit = if e.kind() == std::io::ErrorKind::NotFound {
        EXIT_NOT_FOUND
    } else {
        EXIT_CANNOT_EXEC
    };
    fail(
        exit,
        "EXEC_FAILED",
        profile,
        &format!("{}: {e}", args.argv[0].to_string_lossy()),
    )
}

/// `--restricted`: runs `argv` in the Windows agent CLI tree's restricted token and exits with
/// its code (#189 option B); a failure to start it is `SANDBOX_UNAVAILABLE`, exit 78.
#[cfg(windows)]
fn restricted(argv: &[std::ffi::OsString]) -> ! {
    match fin_sandbox::windows::restricted::run(argv) {
        Ok(code) => std::process::exit(code as i32),
        Err(e) => fail(
            EXIT_UNAVAILABLE,
            "SANDBOX_UNAVAILABLE",
            Some(Profile::Agent),
            &format!("the restricted CLI tree: {e}"),
        ),
    }
}

#[cfg(not(windows))]
fn restricted(_: &[std::ffi::OsString]) -> ! {
    fail(EXIT_USAGE, "USAGE", None, "--restricted is Windows only")
}

/// Writes a `SANDBOX_VIOLATION` line on the request channel, which only the launcher holds (the
/// program shares stderr and could forge lines there). Where the channel is one-way (a plain
/// pipe, as in the suites) the line goes to stderr instead, which a parent must not trust.
#[cfg(windows)]
fn violation(line: &str) {
    let sent = REPORT
        .lock()
        .ok()
        .and_then(|mut held| held.as_mut().map(|f| writeln!(f, "{line}").is_ok()))
        .unwrap_or(false);
    if !sent {
        eprintln!("{line}");
    }
}

/// Reads the request from the inherited descriptor to its end; the descriptor is kept for
/// [`REPORT`] and closes at `exec` (close-on-exec) or exit.
fn read_fd(fd: i32) -> Result<Vec<u8>, String> {
    let mut file = os::take_fd(fd)?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(MAX_REQUEST + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("descriptor {fd}: {e}"))?;
    if let Ok(mut held) = REPORT.lock() {
        *held = Some(file);
    }
    if bytes.len() as u64 > MAX_REQUEST {
        return Err(format!("the request is larger than {MAX_REQUEST} bytes"));
    }
    Ok(bytes)
}

#[cfg(unix)]
mod os {
    use std::fs::File;
    use std::os::fd::FromRawFd;
    use std::os::unix::process::CommandExt;

    use fin_sandbox::SandboxPolicy;

    pub fn take_fd(fd: i32) -> Result<File, String> {
        // SAFETY: `fcntl(F_GETFD)` only queries the descriptor.
        if unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
            return Err(format!(
                "descriptor {fd}: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: the descriptor is open and was handed to this process to own; nothing else in
        // it uses the number.
        Ok(unsafe { File::from_raw_fd(fd) })
    }

    #[cfg(target_os = "linux")]
    pub fn apply(policy: &SandboxPolicy, _mark: Option<&str>) -> Result<(), String> {
        fin_sandbox::linux::apply::restrict_self(policy).map_err(|e| e.to_string())?;
        if let Some(n) = policy.limits.open_files {
            open_files(n)?;
        }
        Ok(())
    }

    /// Seatbelt on the forked child, carrying the session's mark, which the program inherits
    /// across `exec` (what `sandbox-exec` does, without the profile on argv), then
    /// `RLIMIT_NOFILE`.
    #[cfg(target_os = "macos")]
    pub fn apply(policy: &SandboxPolicy, mark: Option<&str>) -> Result<(), String> {
        fin_sandbox::macos::apply::restrict_self(policy, None, mark).map_err(|e| e.to_string())?;
        if let Some(n) = policy.limits.open_files {
            open_files(n)?;
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    pub fn apply(_policy: &SandboxPolicy, _mark: Option<&str>) -> Result<(), String> {
        Err("the launcher sandbox of this OS".into())
    }

    #[cfg(target_os = "linux")]
    pub fn namespaces() -> fin_sandbox::Namespaces {
        fin_sandbox::linux::namespace::probe()
    }

    #[cfg(not(target_os = "linux"))]
    pub fn namespaces() -> fin_sandbox::Namespaces {
        fin_sandbox::Namespaces::NotApplicable
    }

    /// The namespace of Decision 26 where the probe shows this host can make it; where the
    /// host refuses it, nothing (seccomp still refuses `AF_UNIX`). Any other
    /// probe failure, and a failure after a successful probe, is an error.
    #[cfg(target_os = "linux")]
    pub fn hide_sockets(policy: &SandboxPolicy, home: &std::path::Path) -> Result<(), String> {
        use fin_sandbox::linux::namespace::{self, Outcome};
        match namespace::probe_outcome() {
            Outcome::Available => {}
            Outcome::NotPermitted(_) => return Ok(()),
            Outcome::Failed(e) => return Err(format!("the socket namespace probe: {e}")),
        }
        let xdg = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
        let layout = namespace::plan(policy, Some(home), xdg.as_deref());
        namespace::enter(&layout).map_err(|e| format!("the socket namespace: {e}"))
    }

    #[cfg(not(target_os = "linux"))]
    pub fn hide_sockets(_policy: &SandboxPolicy, _home: &std::path::Path) -> Result<(), String> {
        Ok(())
    }

    /// `RLIMIT_NOFILE` to `n` (never above the current hard limit).
    fn open_files(n: u32) -> Result<(), String> {
        // SAFETY: plain data, written by getrlimit before use.
        let mut r: libc::rlimit = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer.
        if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) } != 0 {
            return Err(format!("getrlimit: {}", std::io::Error::last_os_error()));
        }
        let n = libc::rlim_t::from(n).min(r.rlim_max);
        let r = libc::rlimit {
            rlim_cur: n,
            rlim_max: n,
        };
        // SAFETY: a valid pointer to an initialised value.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &r) } != 0 {
            return Err(format!("setrlimit: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }

    /// Marks every descriptor from 3 up close-on-exec: `close_range(CLOSE_RANGE_CLOEXEC)` on
    /// Linux, `fcntl` on each open one on macOS (`fds`, #190); else on each number below the
    /// soft `RLIMIT_NOFILE` (an older kernel, a seccomp profile). Any failure is an error.
    pub fn cloexec_from_3() -> Result<(), String> {
        #[cfg(target_os = "linux")]
        // SAFETY: `close_range` with `CLOSE_RANGE_CLOEXEC` only sets flags on descriptors.
        if unsafe {
            libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            )
        } == 0
        {
            return Ok(());
        }
        let fds = match fin_sandbox::macos::fds::open_descriptors() {
            Some(fds) => fds,
            None => {
                // SAFETY: plain data, written by getrlimit before use.
                let mut r: libc::rlimit = unsafe { std::mem::zeroed() };
                // SAFETY: a valid out pointer.
                if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) } != 0 {
                    return Err(format!("getrlimit: {}", std::io::Error::last_os_error()));
                }
                (3..i32::try_from(r.rlim_cur.min(1 << 20)).unwrap_or(1 << 20)).collect()
            }
        };
        for fd in fds.into_iter().filter(|&fd| fd >= 3) {
            // SAFETY: `fcntl` only queries and sets descriptor flags.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if flags < 0 {
                continue; // not open
            }
            // SAFETY: as above.
            if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0 {
                return Err(format!(
                    "descriptor {fd}: {}",
                    std::io::Error::last_os_error()
                ));
            }
        }
        Ok(())
    }

    /// Points the standard streams at `/dev/null` (the launcher after the fork).
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn streams_to_null() {
        // SAFETY: a NUL-terminated path; dup2 onto the standard streams, then close.
        unsafe {
            let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC);
            if null >= 0 {
                for fd in 0..3 {
                    libc::dup2(null, fd);
                }
                if null > 2 {
                    libc::close(null);
                }
            }
        }
    }

    /// Replaces the process with `argv`, without [`launch::SOCKET_ENV`] (the policy is
    /// already applied to this process). Returns only on failure.
    pub fn exec(
        _req: &fin_sandbox::launch::LaunchRequest,
        _policy: &SandboxPolicy,
        _confine: bool,
        argv: &[std::ffi::OsString],
    ) -> std::io::Error {
        let mut cmd = std::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]);
        for v in fin_sandbox::launch::SOCKET_ENV {
            cmd.env_remove(v);
        }
        cmd.exec()
    }
}

#[cfg(windows)]
mod os {
    use std::fs::File;
    use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};

    use fin_sandbox::SandboxPolicy;
    use fin_sandbox::launch::{EXIT_UNAVAILABLE, LaunchRequest, SOCKET_ENV, failure_line};
    use fin_sandbox::windows::launcher::{self, Failure};
    use fin_sandbox::windows::plan;
    use windows_sys::Win32::Foundation::{
        DUPLICATE_SAME_ACCESS, DuplicateHandle, GetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT,
        SetHandleInformation,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    type InvalidParameter =
        Option<unsafe extern "C" fn(*const u16, *const u16, *const u16, u32, usize)>;

    unsafe extern "C" {
        fn _get_osfhandle(fd: i32) -> isize;
        fn _close(fd: i32) -> i32;
        fn _set_thread_local_invalid_parameter_handler(h: InvalidParameter) -> InvalidParameter;
    }

    unsafe extern "C" fn ignore(_: *const u16, _: *const u16, _: *const u16, _: u32, _: usize) {}

    /// `_get_osfhandle(fd)`, or -1: a number that is not a C runtime descriptor (a handle
    /// value) would otherwise reach the runtime's invalid-parameter handler, which ends the
    /// process with a fast-fail.
    fn crt_handle(fd: i32) -> isize {
        // SAFETY: the handler is this thread's, replaced for the one lookup and restored.
        unsafe {
            let old = _set_thread_local_invalid_parameter_handler(Some(ignore));
            let h = _get_osfhandle(fd);
            _set_thread_local_invalid_parameter_handler(old);
            h
        }
    }

    /// The request's pipe: C runtime descriptor `fd` (how Node passes `stdio[3]`), else an
    /// inherited handle whose value is `fd`. Taken over, so nothing else can read it.
    pub fn take_fd(fd: i32) -> Result<File, String> {
        let crt = crt_handle(fd);
        if crt != -1 && crt != -2 {
            let mut dup: HANDLE = std::ptr::null_mut();
            // SAFETY: a handle of this process, duplicated without inheritance, then the
            // descriptor (and its handle) closed.
            unsafe {
                let me = GetCurrentProcess();
                if DuplicateHandle(me, crt as HANDLE, me, &mut dup, 0, 0, DUPLICATE_SAME_ACCESS)
                    == 0
                {
                    return Err(format!(
                        "descriptor {fd}: {}",
                        std::io::Error::last_os_error()
                    ));
                }
                _close(fd);
                return Ok(File::from(OwnedHandle::from_raw_handle(dup as RawHandle)));
            }
        }
        let h = fd as usize as HANDLE;
        let mut flags = 0u32;
        // SAFETY: only queries the handle's flags.
        if unsafe { GetHandleInformation(h, &mut flags) } == 0 {
            return Err(format!(
                "descriptor {fd}: {}",
                std::io::Error::last_os_error()
            ));
        }
        // Not inheritable: nothing the launcher starts may receive it (review B3).
        // SAFETY: only the handle's inherit flag changes.
        if unsafe { SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) } == 0 {
            return Err(format!(
                "descriptor {fd}: {}",
                std::io::Error::last_os_error()
            ));
        }
        // SAFETY: an open handle handed to this process to own.
        Ok(File::from(unsafe {
            OwnedHandle::from_raw_handle(h as RawHandle)
        }))
    }

    /// Nothing to apply in-process: the container is made at the start.
    pub fn apply(_policy: &SandboxPolicy, _mark: Option<&str>) -> Result<(), String> {
        Ok(())
    }

    /// The handle list of the start passes the standard handles alone.
    pub fn cloexec_from_3() -> Result<(), String> {
        Ok(())
    }

    pub fn namespaces() -> fin_sandbox::Namespaces {
        fin_sandbox::Namespaces::NotApplicable
    }

    pub fn hide_sockets(_policy: &SandboxPolicy, _home: &std::path::Path) -> Result<(), String> {
        Ok(())
    }

    /// Runs `argv` in its container (`enforced`), or unconfined (the F2 stub), and leaves with
    /// its exit code. Returns only when the program cannot be started.
    pub fn exec(
        req: &LaunchRequest,
        policy: &SandboxPolicy,
        enforced: bool,
        argv: &[std::ffi::OsString],
    ) -> std::io::Error {
        let profile = Some(req.profile());
        if !enforced {
            let mut cmd = std::process::Command::new(&argv[0]);
            cmd.args(&argv[1..]);
            for v in SOCKET_ENV {
                cmd.env_remove(v);
            }
            return match cmd.status() {
                Ok(s) => std::process::exit(s.code().unwrap_or(1)),
                Err(e) => e,
            };
        }
        let unavailable = |need: String| -> ! {
            eprintln!("{}", failure_line("SANDBOX_UNAVAILABLE", profile, &need));
            std::process::exit(EXIT_UNAVAILABLE)
        };
        let plan = plan::launch(req, policy).unwrap_or_else(|e| unavailable(e));
        match launcher::run(req.profile(), policy, &plan, argv, &mut super::violation) {
            Ok(code) => std::process::exit(code),
            Err(Failure::Setup(need)) => unavailable(need),
            Err(Failure::Start(e)) => e,
        }
    }
}

#[cfg(not(any(unix, windows)))]
mod os {
    use fin_sandbox::SandboxPolicy;

    pub fn take_fd(fd: i32) -> Result<std::fs::File, String> {
        Err(format!("descriptor {fd}: no launcher on this OS"))
    }

    pub fn apply(_policy: &SandboxPolicy, _mark: Option<&str>) -> Result<(), String> {
        Err("no launcher sandbox on this OS".into())
    }

    pub fn cloexec_from_3() -> Result<(), String> {
        Ok(())
    }

    pub fn namespaces() -> fin_sandbox::Namespaces {
        fin_sandbox::Namespaces::NotApplicable
    }

    pub fn hide_sockets(_policy: &SandboxPolicy, _home: &std::path::Path) -> Result<(), String> {
        Ok(())
    }

    pub fn exec(
        _req: &fin_sandbox::launch::LaunchRequest,
        _policy: &SandboxPolicy,
        _enforced: bool,
        _argv: &[std::ffi::OsString],
    ) -> std::io::Error {
        std::io::Error::other("no launcher sandbox on this OS")
    }
}
