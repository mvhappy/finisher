//! The seccomp filter (plan 7C Decision 11, spec §8.3), compiled with `seccompiler` from the
//! tables of [`super::syscalls`], once per table and cached for the process.
//!
//! A `seccompiler` program has one answer for the calls it matches, so a profile's filter is a
//! **stack of four programs**, one per answer; the kernel runs every program and keeps the
//! strongest answer (kill, then the error, then allow), so the order they are installed in
//! does not matter and no call is matched by two of them. Each program starts with the
//! library's architecture check (`AUDIT_ARCH_*` of this build; any other ABI, 32-bit compat on
//! x86-64 and aarch64 above all, is `SECCOMP_RET_KILL_PROCESS`):
//!
//! 1. **kill**: on x86-64 every x32 number (the x32 bit set, [`syscalls::X32_SPAN`] of them);
//! 2. **`EPERM`**: [`syscalls::EPERM`], `personality` but the query, `clone` with a namespace
//!    flag, and for `worker` `fork`, `vfork` and `clone` without `CLONE_THREAD`;
//! 3. **`EACCES`**: `socket()` outside the table's families (`AF_UNIX` for every profile) and
//!    `listen` (the ephemeral-port listener of Decision 6a; Landlock already refuses `bind`);
//! 4. **`ENOSYS`**: `clone3`, so glibc and the other runtimes fall back to `clone`.
//!
//! Calls the filter answers `ALLOW` whatever their arguments are cached by the kernel's
//! per-filter action cache (5.11+), so the long x32 list costs nothing on them.
//!
//! [`Filters::install`] is a raw `prctl` and `seccomp` per program on prepared data, so it may
//! run between `fork` and `exec` (`pre_exec`), where nothing may allocate.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen as Len, SeccompCmpOp as Op,
    SeccompCondition as Cond, SeccompFilter, SeccompRule, TargetArch, sock_filter,
};

use super::syscalls::{self, Sockets, Table};
use crate::error::ApplyError;
use crate::policy::{Net, Profile};

/// What a program answers for the calls it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// `SECCOMP_RET_KILL_PROCESS`: the process dies of `SIGSYS`.
    Kill,
    /// `SECCOMP_RET_ERRNO`: the call fails with this errno.
    Errno(i32),
}

/// A profile's compiled filter: its programs, in the order they are installed.
#[derive(Debug)]
pub struct Filters {
    programs: Vec<(Answer, BpfProgram)>,
}

/// `seccompiler` keys rules by `i64`, which `libc::c_long` (a call number) is on every 64-bit
/// architecture this builds for.
type Rules = BTreeMap<i64, Vec<SeccompRule>>;

fn cond(arg: u8, op: Op, value: u64) -> Result<Cond, String> {
    Cond::new(arg, Len::Dword, op, value).map_err(|e| e.to_string())
}

fn rule(conds: Vec<Cond>) -> Result<SeccompRule, String> {
    SeccompRule::new(conds).map_err(|e| e.to_string())
}

/// Program 1: the x32 numbers (x86-64; elsewhere only the architecture check).
fn kill_rules() -> Rules {
    #[allow(unused_mut)]
    let mut r = Rules::new();
    #[cfg(target_arch = "x86_64")]
    for n in 0..syscalls::X32_SPAN {
        r.insert(syscalls::X32_SYSCALL_BIT | n, vec![]);
    }
    r
}

/// Program 2.
fn eperm_rules(t: Table) -> Result<Rules, String> {
    let mut r = Rules::new();
    for (_, nr) in syscalls::EPERM {
        r.insert(*nr, vec![]);
    }
    let personality = syscalls::PERSONALITY_ALLOWED
        .iter()
        .map(|v| cond(0, Op::Ne, *v))
        .collect::<Result<Vec<_>, _>>()?;
    r.insert(libc::SYS_personality, vec![rule(personality)?]);
    let mut clone = syscalls::CLONE_NAMESPACES
        .iter()
        .map(|f| rule(vec![cond(0, Op::MaskedEq(*f), *f)?]))
        .collect::<Result<Vec<_>, _>>()?;
    if t.no_processes {
        let thread = syscalls::CLONE_THREAD;
        clone.push(rule(vec![cond(0, Op::MaskedEq(thread), 0)?])?);
        for (_, nr) in syscalls::PROCESS_CALLS {
            r.insert(*nr, vec![]);
        }
    }
    r.insert(libc::SYS_clone, clone);
    Ok(r)
}

/// Program 3.
fn eacces_rules(t: Table) -> Result<Rules, String> {
    let mut r = Rules::new();
    r.insert(libc::SYS_listen, vec![]);
    let ip_only = || {
        syscalls::IP_FAMILIES
            .iter()
            .map(|f| cond(0, Op::Ne, *f))
            .collect::<Result<Vec<_>, _>>()
    };
    let socket = match t.sockets {
        Sockets::None => vec![],
        Sockets::Ip => {
            let mut other = ip_only()?;
            other.push(cond(0, Op::Ne, syscalls::AF_NETLINK)?);
            vec![
                rule(other)?,
                rule(vec![
                    cond(0, Op::Eq, syscalls::AF_NETLINK)?,
                    cond(2, Op::Ne, syscalls::NETLINK_ROUTE)?,
                ])?,
            ]
        }
        Sockets::LoopbackStream => {
            let mut rules = vec![rule(ip_only()?)?];
            for ty in (0..=syscalls::SOCK_TYPE_MASK).filter(|t| *t != syscalls::SOCK_STREAM) {
                let mask = syscalls::SOCK_TYPE_MASK;
                rules.push(rule(vec![cond(1, Op::MaskedEq(mask), ty)?])?);
            }
            rules
        }
    };
    r.insert(libc::SYS_socket, socket);
    Ok(r)
}

/// Program 4.
fn enosys_rules() -> Rules {
    syscalls::ENOSYS
        .iter()
        .map(|(_, nr)| (*nr, vec![]))
        .collect()
}

fn program(rules: Rules, answer: Answer, arch: TargetArch) -> Result<BpfProgram, String> {
    let on_match = match answer {
        Answer::Kill => SeccompAction::KillProcess,
        Answer::Errno(e) => SeccompAction::Errno(e as u32),
    };
    let f = SeccompFilter::new(rules, SeccompAction::Allow, on_match, arch)
        .map_err(|e| e.to_string())?;
    f.try_into()
        .map_err(|e: seccompiler::BackendError| e.to_string())
}

/// Compiles `t` for this build's architecture.
pub fn compile(t: Table) -> Result<Filters, String> {
    let arch = TargetArch::try_from(std::env::consts::ARCH).map_err(|e| e.to_string())?;
    let programs = vec![
        (Answer::Kill, kill_rules()),
        (Answer::Errno(libc::EPERM), eperm_rules(t)?),
        (Answer::Errno(libc::EACCES), eacces_rules(t)?),
        (Answer::Errno(libc::ENOSYS), enosys_rules()),
    ]
    .into_iter()
    .map(|(a, rules)| Ok((a, program(rules, a, arch)?)))
    .collect::<Result<_, String>>()?;
    Ok(Filters { programs })
}

static CACHE: [OnceLock<Result<Filters, String>>; Table::ALL.len()] =
    [const { OnceLock::new() }; Table::ALL.len()];

/// The cached filter of `t` (compiled on first use).
pub fn for_table(t: Table) -> Result<&'static Filters, ApplyError> {
    CACHE[t.index()]
        .get_or_init(|| compile(t))
        .as_ref()
        .map_err(|e| ApplyError::Os {
            call: "seccomp filter".into(),
            error: e.clone(),
        })
}

/// The cached filter of a policy's profile and network.
pub fn filters(profile: Profile, net: &Net) -> Result<&'static Filters, ApplyError> {
    for_table(Table::of(profile, net))
}

/// Compiles every table now (start-up), so a filter that cannot be built fails before any
/// process needs it.
pub fn compile_all() -> Result<(), ApplyError> {
    for t in Table::ALL {
        for_table(t)?;
    }
    Ok(())
}

impl Filters {
    /// The programs and their answers, in install order (tests read them).
    pub fn programs(&self) -> impl Iterator<Item = (Answer, &[sock_filter])> {
        self.programs.iter().map(|(a, p)| (*a, p.as_slice()))
    }

    /// Installs every program on the calling thread (`PR_SET_NO_NEW_PRIVS` first). Raw calls
    /// on prepared data, nothing allocated: safe between `fork` and `exec`.
    pub fn install(&self) -> std::io::Result<()> {
        for (_, p) in &self.programs {
            seccompiler::apply_filter(p).map_err(io)?;
        }
        Ok(())
    }

    /// [`Filters::install`] on every thread of the process (`SECCOMP_FILTER_FLAG_TSYNC`).
    pub fn install_all_threads(&self) -> std::io::Result<()> {
        for (_, p) in &self.programs {
            seccompiler::apply_filter_all_threads(p).map_err(io)?;
        }
        Ok(())
    }
}

/// The OS error inside a `seccompiler` failure (no allocation: only `Os` errors are made).
fn io(e: seccompiler::Error) -> std::io::Error {
    match e {
        seccompiler::Error::Prctl(e) | seccompiler::Error::Seccomp(e) => e,
        // Another thread's filters are not an ancestor of ours: TSYNC cannot reach it.
        seccompiler::Error::ThreadSync(_) => std::io::Error::from_raw_os_error(libc::EBUSY),
        _ => std::io::Error::from_raw_os_error(libc::EINVAL),
    }
}

/// Whether this host can install the filter: seccomp filters with the kill-process and errno
/// answers (`CONFIG_SECCOMP_FILTER`; a container profile may refuse the `seccomp` call).
pub fn available() -> Result<(), String> {
    // `SECCOMP_GET_ACTION_AVAIL` is Linux 4.14+, far below the 6.2 floor.
    for (name, action) in [
        ("SECCOMP_RET_KILL_PROCESS", libc::SECCOMP_RET_KILL_PROCESS),
        ("SECCOMP_RET_ERRNO", libc::SECCOMP_RET_ERRNO),
    ] {
        let a: u32 = action;
        // SAFETY: a query; the kernel reads one u32 from a valid pointer.
        let r = unsafe {
            libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_GET_ACTION_AVAIL,
                0,
                &raw const a,
            )
        };
        if r != 0 {
            let e = std::io::Error::last_os_error();
            return Err(format!("seccomp filters with {name} ({e})"));
        }
    }
    Ok(())
}

#[cfg(any(test, feature = "test-hooks"))]
pub mod eval;
