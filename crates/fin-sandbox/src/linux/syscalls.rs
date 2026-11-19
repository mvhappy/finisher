//! The seccomp refusal tables (plan 7C Decision 11, spec §8.3), as data: which calls each
//! profile refuses and with which answer. [`super::seccomp`] compiles them with `seccompiler`.
//! Numbers are this build's architecture's (`libc::SYS_*`), so a table never names a call of
//! another ABI; the filter's architecture check kills every other ABI before these are read.

use crate::policy::{Net, Profile};

/// What `socket()` may create.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Sockets {
    /// `AF_INET` and `AF_INET6` of any type (TCP is then Landlock's; UDP stays open, for DNS),
    /// and `AF_NETLINK` with `NETLINK_ROUTE` only (`getifaddrs`: Node's and Bun's
    /// `os.networkInterfaces()`, which Claude Code calls; glibc's `AI_ADDRCONFIG` check). The
    /// `agent` profile (open egress, owner decision 5).
    Ip,
    /// `AF_INET` and `AF_INET6` stream sockets only: the agent listener's TCP and nothing else
    /// (no UDP, no raw or packet sockets). A `hook` that declares `fin`.
    LoopbackStream,
    /// No `socket()` at all. A `hook` without network, `worker` and `plugin`.
    None,
}

/// One profile's filter, as data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Table {
    pub sockets: Sockets,
    /// `fork`, `vfork` and `clone` without `CLONE_THREAD` refused (`worker`, Decision 8).
    pub no_processes: bool,
}

impl Table {
    /// Every distinct table, in a fixed order (the cache's index).
    pub const ALL: [Table; 4] = [
        Table {
            sockets: Sockets::Ip,
            no_processes: false,
        },
        Table {
            sockets: Sockets::LoopbackStream,
            no_processes: false,
        },
        Table {
            sockets: Sockets::None,
            no_processes: false,
        },
        Table {
            sockets: Sockets::None,
            no_processes: true,
        },
    ];

    /// The table a policy's profile and network take.
    pub fn of(profile: Profile, net: &Net) -> Table {
        let sockets = match (profile, net) {
            (Profile::Agent, _) => Sockets::Ip,
            (Profile::Hook, Net::Loopback { .. }) => Sockets::LoopbackStream,
            _ => Sockets::None,
        };
        Table {
            sockets,
            no_processes: profile == Profile::Worker,
        }
    }

    pub(crate) fn index(self) -> usize {
        Table::ALL
            .iter()
            .position(|t| *t == self)
            .expect("every table is listed")
    }
}

/// Refused with `EPERM` in every profile, unconditionally (Decision 11): taking descriptors
/// or memory from other processes, kernel keyrings, BPF and perf, `userfaultfd`, every mount
/// and namespace call (the new mount API whole: `fsconfig`, `fspick` and `mount_setattr` with
/// the listed `fsopen`, `fsmount`, `move_mount`, `open_tree`), kexec and kernel modules
/// (`delete_module` with the listed `init_module`/`finit_module`), and `io_uring`, whose
/// operations would create sockets and open files past the filtered entry points.
pub const EPERM: &[(&str, libc::c_long)] = &[
    ("ptrace", libc::SYS_ptrace),
    ("process_vm_readv", libc::SYS_process_vm_readv),
    ("process_vm_writev", libc::SYS_process_vm_writev),
    ("pidfd_getfd", libc::SYS_pidfd_getfd),
    ("keyctl", libc::SYS_keyctl),
    ("add_key", libc::SYS_add_key),
    ("request_key", libc::SYS_request_key),
    ("bpf", libc::SYS_bpf),
    ("perf_event_open", libc::SYS_perf_event_open),
    ("userfaultfd", libc::SYS_userfaultfd),
    ("mount", libc::SYS_mount),
    ("umount2", libc::SYS_umount2),
    ("pivot_root", libc::SYS_pivot_root),
    ("move_mount", libc::SYS_move_mount),
    ("open_tree", libc::SYS_open_tree),
    ("fsopen", libc::SYS_fsopen),
    ("fsconfig", libc::SYS_fsconfig),
    ("fsmount", libc::SYS_fsmount),
    ("fspick", libc::SYS_fspick),
    ("mount_setattr", libc::SYS_mount_setattr),
    ("unshare", libc::SYS_unshare),
    ("setns", libc::SYS_setns),
    ("kexec_load", libc::SYS_kexec_load),
    #[cfg(any(
        target_arch = "x86_64",
        target_arch = "aarch64",
        target_arch = "riscv64"
    ))]
    ("kexec_file_load", libc::SYS_kexec_file_load),
    ("init_module", libc::SYS_init_module),
    ("finit_module", libc::SYS_finit_module),
    ("delete_module", libc::SYS_delete_module),
    ("io_uring_setup", libc::SYS_io_uring_setup),
    ("io_uring_enter", libc::SYS_io_uring_enter),
    ("io_uring_register", libc::SYS_io_uring_register),
];

/// `personality` is refused (`EPERM`) for every persona but the query (`0xffffffff`) and
/// `PER_LINUX` (0): changing it turns off address-space randomisation or makes reads imply
/// execute, while the query is what runtimes ask at start.
pub const PERSONALITY_ALLOWED: [u64; 2] = [0, 0xffff_ffff];

/// The namespace flags `clone` may not carry (`EPERM`); `unshare` and `setns` are refused
/// whole. `CLONE_NEWTIME` (0x80) is left out: in `clone`'s flags those bits are the exit signal.
pub const CLONE_NAMESPACES: [u64; 7] = [
    libc::CLONE_NEWNS as u64,
    libc::CLONE_NEWCGROUP as u64,
    libc::CLONE_NEWUTS as u64,
    libc::CLONE_NEWIPC as u64,
    libc::CLONE_NEWUSER as u64,
    libc::CLONE_NEWPID as u64,
    libc::CLONE_NEWNET as u64,
];

/// `CLONE_THREAD`: a `clone` without it starts a process (refused for `worker`).
pub const CLONE_THREAD: u64 = libc::CLONE_THREAD as u64;

/// The process-creation calls a `worker` may not make at all (`EPERM`). aarch64 and riscv64
/// have neither; their `fork` is `clone`.
#[cfg(target_arch = "x86_64")]
pub const PROCESS_CALLS: &[(&str, libc::c_long)] =
    &[("fork", libc::SYS_fork), ("vfork", libc::SYS_vfork)];
#[cfg(not(target_arch = "x86_64"))]
pub const PROCESS_CALLS: &[(&str, libc::c_long)] = &[];

/// `clone3` answers `ENOSYS` in every profile: its flags are in memory the filter cannot read,
/// and glibc (2.34+, threads and `posix_spawn`) and the other runtimes fall back to `clone`,
/// whose flags it can, only on `ENOSYS`.
pub const ENOSYS: &[(&str, libc::c_long)] = &[("clone3", libc::SYS_clone3)];

/// The socket families an [`Sockets::Ip`] profile keeps; `AF_NETLINK` only with
/// [`NETLINK_ROUTE`].
pub const IP_FAMILIES: [u64; 2] = [libc::AF_INET as u64, libc::AF_INET6 as u64];
pub const AF_NETLINK: u64 = libc::AF_NETLINK as u64;
pub const NETLINK_ROUTE: u64 = libc::NETLINK_ROUTE as u64;
/// `socket()`'s type without `SOCK_NONBLOCK`/`SOCK_CLOEXEC` (the kernel's `SOCK_TYPE_MASK`).
pub const SOCK_TYPE_MASK: u64 = 0xf;
pub const SOCK_STREAM: u64 = libc::SOCK_STREAM as u64;

/// The x32 ABI's numbers on x86-64 (`__X32_SYSCALL_BIT`): a second number space the native
/// tables would not match, so the filter kills a call from it (spec §8.3). The kernel
/// dispatches an x32 call only below `X32_NR_syscalls` (548 at the time of writing: the shared
/// numbers, then 512–547); [`X32_SPAN`] covers that with room for new calls.
#[cfg(target_arch = "x86_64")]
pub const X32_SYSCALL_BIT: i64 = 0x4000_0000;
#[cfg(target_arch = "x86_64")]
pub const X32_SPAN: i64 = 640;
