//! Landlock (spec §8.3, plan 7C Decision 10): a policy's enumerated roots become one ruleset
//! at the kernel's ABI, which must be 3 or newer (kernel 6.2, owner decision D31).
//!
//! The rights, per root kind:
//! - **read roots**: `READ_FILE`, `READ_DIR`, and `EXECUTE` for every profile but `worker`
//!   (a worker applies its sandbox after its own `exec` and never starts a program);
//! - **write roots**: the read rights, `WRITE_FILE`, `TRUNCATE`, `REMOVE_*`, `MAKE_DIR`,
//!   `MAKE_REG`, `MAKE_SYM` and `REFER`; `MAKE_FIFO` for `agent` and `hook` (never
//!   `MAKE_SOCK`, Decision 6a); `EXECUTE` for `agent` only (scripts in its workspace).
//!   `REFER` exists only here, so a link
//!   or rename can only move a file between write roots, never in from a read-only, protected
//!   or unlisted tree (the kernel also refuses any move that would gain a right);
//! - **devices**: `READ_FILE` (and `READ_DIR` for a directory), plus `WRITE_FILE` and
//!   `IOCTL_DEV` (ABI ≥ 5) for read-write nodes;
//! - **pathname sockets** (ABI ≥ 9): `RESOLVE_UNIX` on `unix_sockets` only.
//!
//! Every right the ABI knows is handled, so `MAKE_CHAR`, `MAKE_BLOCK` and anything not granted
//! above is refused everywhere. At ABI ≥ 4 TCP is handled too: `bind` never, for every profile
//! (Decision 6a); `connect` only to the ports of [`Net`] for every profile but `agent`, whose
//! `connect` is not handled (Landlock scopes it by port alone, whatever the address: owner
//! decision 2026-11-26, #551). At ABI ≥ 6 abstract sockets and signals are scoped to the domain.
//!
//! A root is opened `O_PATH` by `openat2` with `RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS`;
//! a link anywhere on its path is refused (the caller resolved links, and a parent swapped for
//! a link after that must not redirect the grant), a read-write device must be a character
//! device, a root in [`SandboxPolicy::files`] must be a regular file that exists (checked on
//! the descriptor the rule is built from: a directory would be a subtree grant; one inside a
//! folder root is read through that folder's rule, unless it is a `one_link` root), and any other
//! root that does not exist is skipped: Landlock cannot grant a path that is not there, and
//! nothing can create it later, because its parent is not granted.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use ::landlock::{
    ABI, Access, AccessFs, AccessNet, BitFlags, CompatLevel, Compatible, NetPort, PathBeneath,
    Ruleset, RulesetAttr, RulesetCreated, RulesetCreatedAttr, Scope,
};

use crate::enumerate::{Enumerated, Fs, enumerate};
use crate::error::ApplyError;
use crate::policy::{DeviceAccess, Net, Profile, SandboxPolicy};

/// The lowest ABI a profile is applied at.
pub const MIN_ABI: u32 = 3;
/// What a host below [`MIN_ABI`] lacks (`SANDBOX_UNAVAILABLE.need`).
pub const NEED: &str = "kernel ≥ 6.2";
/// The ABI from which `LANDLOCK_RESTRICT_SELF_TSYNC` restricts every thread.
pub const TSYNC_ABI: u32 = 8;
/// The ABI that scopes abstract sockets and signals to the domain (kernel 6.12). Below it a
/// confined process can signal one outside its domain (the residual of `linux/reaper.rs`).
pub const SCOPE_ABI: u32 = 6;

/// A Landlock ABI version as the kernel reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Abi(pub u32);

/// What the kernel's version query answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Abi(Abi),
    /// Landlock is not built in or not enabled (`EOPNOTSUPP`, `ENOSYS`), or a seccomp profile
    /// refuses the call (`EPERM`, Docker's default): F2, spec §8.9.
    Disabled {
        errno: i32,
    },
    /// Any other answer: not understood, so the sandbox fails closed.
    Unknown {
        ret: i64,
        errno: i32,
    },
}

impl Support {
    /// The ABI, or why there is none.
    pub fn abi(self) -> Result<Abi, ApplyError> {
        match self {
            Support::Abi(a) => Ok(a),
            Support::Disabled { errno } => Err(ApplyError::Disabled {
                reason: format!("landlockDisabled: {}", io::Error::from_raw_os_error(errno)),
            }),
            Support::Unknown { ret, errno } => Err(ApplyError::Unavailable {
                need: format!(
                    "a Landlock version query that answers (returned {ret}, errno {errno})"
                ),
            }),
        }
    }
}

/// `landlock_create_ruleset(NULL, 0, LANDLOCK_CREATE_RULESET_VERSION)`. This is the only
/// status source: `PR_GET_SECCOMP` is not consulted (Docker reports 2 there while Landlock
/// works; S9).
pub fn query() -> Support {
    // SAFETY: with a null attribute, size 0 and the VERSION flag the call reads nothing and
    // only returns the ABI or an error.
    let ret = unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<libc::c_void>(),
            0usize,
            1u32, // LANDLOCK_CREATE_RULESET_VERSION
        )
    };
    let errno = if ret < 0 {
        io::Error::last_os_error().raw_os_error().unwrap_or(0)
    } else {
        0
    };
    classify(ret, errno)
}

/// The query's answer, classified (pure, for tests).
pub fn classify(ret: i64, errno: i32) -> Support {
    if ret > 0 {
        return match u32::try_from(ret) {
            Ok(v) => Support::Abi(Abi(v)),
            Err(_) => Support::Unknown { ret, errno },
        };
    }
    match errno {
        libc::EPERM | libc::ENOSYS | libc::EOPNOTSUPP => Support::Disabled { errno },
        _ => Support::Unknown { ret, errno },
    }
}

fn os(call: &str) -> impl FnOnce(::landlock::RulesetError) -> ApplyError + '_ {
    move |e| ApplyError::Os {
        call: call.into(),
        error: e.to_string(),
    }
}

/// The ruleset of `policy` at `abi`: validates and enumerates the policy against the real
/// filesystem, then [`ruleset_from`].
pub fn ruleset(policy: &SandboxPolicy, abi: Abi) -> Result<RulesetCreated, ApplyError> {
    if abi.0 < MIN_ABI {
        return Err(unavailable());
    }
    let roots = enumerate(policy, &Fs)?;
    ruleset_from(policy, &roots, abi)
}

fn unavailable() -> ApplyError {
    ApplyError::Unavailable { need: NEED.into() }
}

/// The ruleset for already enumerated roots. Every requested right must be supported at
/// `abi` (`HardRequirement`): an ABI the kernel does not have fails here, never silently.
pub fn ruleset_from(
    policy: &SandboxPolicy,
    roots: &Enumerated,
    abi: Abi,
) -> Result<RulesetCreated, ApplyError> {
    if abi.0 < MIN_ABI {
        return Err(unavailable());
    }
    let v = ABI::from(i32::try_from(abi.0).unwrap_or(i32::MAX));
    let handled = AccessFs::from_all(v);
    let mut rs = Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(handled)
        .map_err(os("handle filesystem access"))?;
    if abi.0 >= 4 {
        rs = rs
            .handle_access(net_handled(policy.profile))
            .map_err(os("handle TCP access"))?;
    }
    if abi.0 >= SCOPE_ABI {
        rs = rs.scope(Scope::from_all(v)).map_err(os("scope"))?;
    }
    let mut rs = rs.create().map_err(os("landlock_create_ruleset"))?;
    let read = read_access(policy.profile) & handled;
    let write = write_access(policy.profile) & handled;
    // A file root the enumeration dropped would be a file left out of the grant set, unless an
    // emitted folder holds it (`minimal`: Codex's package manifest inside the npm package's
    // `vendor/<triple>` toolchain, re-check of ba7e5b1c6): that folder's rule already reads it, so
    // nothing swapped in at its name gains more. A `oneLink` root (inside a denied path) is
    // always granted as itself.
    let emitted = |f: &PathBuf| roots.read.contains(f) || roots.write.contains(f);
    let held = |f: &PathBuf| {
        !policy.one_link.contains(f)
            && roots
                .read
                .iter()
                .chain(&roots.write)
                .any(|r| f.starts_with(r))
    };
    if let Some(f) = policy.files.iter().find(|f| !emitted(f) && !held(f)) {
        return Err(ApplyError::Rule {
            path: f.clone(),
            error: "a file root that is not granted as itself".into(),
        });
    }
    let need = |p: &Path| {
        if policy.one_link.iter().any(|f| f == p) {
            Need::OneLink
        } else if policy.files.iter().any(|f| f == p) {
            Need::File
        } else {
            Need::Any
        }
    };
    for p in &roots.read {
        rs = add_rule(rs, p, read, v, need(p))?;
    }
    for p in &roots.write {
        rs = add_rule(rs, p, write, v, need(p))?;
    }
    for d in &policy.devices {
        let need = match d.access {
            DeviceAccess::ReadWrite => Need::Chr,
            DeviceAccess::Read => Need::Any,
        };
        rs = add_rule(rs, &d.path, device_access(d.access) & handled, v, need)?;
    }
    if abi.0 >= 9 {
        for s in &policy.unix_sockets {
            rs = add_path(rs, s, AccessFs::ResolveUnix.into(), v)?;
        }
    }
    if abi.0 >= 4 {
        for port in connect_ports(policy) {
            rs = rs
                .add_rule(NetPort::new(port, AccessNet::ConnectTcp))
                .map_err(os("add a TCP rule"))?;
        }
    }
    Ok(rs)
}

/// Read roots: read, and execute for the profiles that start programs.
pub fn read_access(profile: Profile) -> BitFlags<AccessFs> {
    let r = AccessFs::ReadFile | AccessFs::ReadDir;
    if profile == Profile::Worker {
        r
    } else {
        r | AccessFs::Execute
    }
}

/// Write roots (see the module documentation).
pub fn write_access(profile: Profile) -> BitFlags<AccessFs> {
    let mut w = AccessFs::ReadFile
        | AccessFs::ReadDir
        | AccessFs::WriteFile
        | AccessFs::Truncate
        | AccessFs::RemoveDir
        | AccessFs::RemoveFile
        | AccessFs::MakeDir
        | AccessFs::MakeReg
        | AccessFs::MakeSym
        | AccessFs::Refer;
    if matches!(profile, Profile::Agent | Profile::Hook) {
        w |= AccessFs::MakeFifo;
    }
    if profile == Profile::Agent {
        w |= AccessFs::Execute;
    }
    w
}

fn device_access(a: DeviceAccess) -> BitFlags<AccessFs> {
    let r = AccessFs::ReadFile | AccessFs::ReadDir;
    match a {
        DeviceAccess::Read => r,
        DeviceAccess::ReadWrite => r | AccessFs::WriteFile | AccessFs::IoctlDev,
    }
}

/// TCP `bind` is handled for every profile and no rule ever grants it; `connect` for every
/// profile but `agent`. Landlock limits `connect` by port alone, whatever the address, so a
/// port list cannot tell loopback from the internet: the agent's open egress (owner decision 5)
/// reaches every port, a local MCP server's included (owner decision 2026-11-26, #551).
fn net_handled(profile: Profile) -> BitFlags<AccessNet> {
    if profile == Profile::Agent {
        AccessNet::BindTcp.into()
    } else {
        AccessNet::BindTcp | AccessNet::ConnectTcp
    }
}

/// The TCP ports `connect` may reach (ABI ≥ 4), for a profile whose `connect` is handled;
/// none for `Net::Open` (the agent's, whose `connect` is not).
pub fn connect_ports(policy: &SandboxPolicy) -> Vec<u16> {
    let mut ports = match &policy.net {
        Net::Open { .. } => Vec::new(),
        Net::Loopback { ports } => ports.clone(),
        Net::None => Vec::new(),
    };
    ports.sort_unstable();
    ports.dedup();
    ports
}

/// What a rule's path must be, checked on the descriptor the rule is built from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Need {
    /// Anything but a link; a missing path is skipped.
    Any,
    /// A character device (a read-write device row); a missing path is skipped.
    Chr,
    /// A regular file that exists ([`SandboxPolicy::files`]).
    File,
    /// A regular file that exists and has one link ([`SandboxPolicy::one_link`]).
    OneLink,
}

/// Adds `path` with `access` (masked to a file's rights when it is not a directory).
fn add_path(
    rs: RulesetCreated,
    path: &Path,
    access: BitFlags<AccessFs>,
    v: ABI,
) -> Result<RulesetCreated, ApplyError> {
    add_rule(rs, path, access, v, Need::Any)
}

/// [`add_path`], with `path` checked against `need`.
fn add_rule(
    rs: RulesetCreated,
    path: &Path,
    access: BitFlags<AccessFs>,
    v: ABI,
    need: Need,
) -> Result<RulesetCreated, ApplyError> {
    let rule_err = |error: String| ApplyError::Rule {
        path: path.to_path_buf(),
        error,
    };
    let fd = match open_path(path) {
        Ok(fd) => fd,
        Err(e)
            if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(libc::ENOTDIR) =>
        {
            if matches!(need, Need::File | Need::OneLink) {
                return Err(rule_err(
                    "does not exist (a file the process is granted)".into(),
                ));
            }
            return Ok(rs);
        }
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => {
            return Err(rule_err("is a symbolic link, or lies under one".into()));
        }
        Err(e) => return Err(rule_err(e.to_string())),
    };
    // SAFETY: `st` is written by fstat before it is read.
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: a valid descriptor and a valid out pointer.
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
        return Err(rule_err(io::Error::last_os_error().to_string()));
    }
    let fmt = st.st_mode & libc::S_IFMT;
    if need == Need::Chr && fmt != libc::S_IFCHR {
        return Err(rule_err("is not a character device".into()));
    }
    if matches!(need, Need::File | Need::OneLink) && fmt != libc::S_IFREG {
        return Err(rule_err("is not a regular file".into()));
    }
    // Landlock grants the inode: inside a denied path, a hard link is another name of the same
    // file, which may be a denied one (`~/.codex/auth.json` linked as the granted binary, #874).
    // Elsewhere any link count is accepted (package stores and job inputs are hard-linked).
    if need == Need::OneLink && st.st_nlink != 1 {
        return Err(rule_err(format!(
            "has {} hard links (a file the process is granted has one)",
            st.st_nlink
        )));
    }
    let access = match fmt {
        libc::S_IFDIR => access,
        libc::S_IFLNK => return Err(rule_err("is a symbolic link".into())),
        _ => access & AccessFs::from_file(v),
    };
    if access.is_empty() {
        return Ok(rs);
    }
    rs.add_rule(PathBeneath::new(fd, access))
        .map_err(|e| rule_err(e.to_string()))
}

/// `openat2(AT_FDCWD, path, O_PATH | O_CLOEXEC, RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS)`:
/// `ELOOP` when any component is a link (`openat2` exists from 5.6, below the 6.2 floor).
fn open_path(path: &Path) -> io::Result<OwnedFd> {
    let c = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL in the path"))?;
    // SAFETY: `open_how` is plain data; all zeroes is a valid value.
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = (libc::O_PATH | libc::O_CLOEXEC) as u64;
    how.resolve = libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_MAGICLINKS;
    // SAFETY: a valid C string and a valid `open_how` of the size passed; the descriptor is
    // owned below.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            c.as_ptr(),
            &how as *const libc::open_how,
            std::mem::size_of::<libc::open_how>(),
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a fresh descriptor nobody else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}
