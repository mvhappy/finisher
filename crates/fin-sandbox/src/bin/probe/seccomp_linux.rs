//! The probe's attempts at the calls the seccomp filter answers (plan 7C Task 4). Each is made
//! so that an unconfined run succeeds or fails with an errno other than the filter's, so the
//! control and the confined run can be told apart (`EPERM` is also what the kernel answers an
//! unprivileged caller for most of these, so the arguments avoid that check):
//!
//! - `socket <family> <type> [protocol]` (numbers), `socketpair`;
//! - `stat <path>` (`lstat`: whether a path is there at all, which no filter or Landlock rule
//!   answers; the namespace's hiding), `netns-is <inode>` (`EXDEV` when this process's
//!   network namespace is another);
//! - `sys <name>`: `ptrace-traceme`, `pidfd-getfd-self`, `process-vm-readv-self`, `bpf-bogus`
//!   (an unknown command: `EINVAL` unconfined), `perf-null` (`EFAULT`), `userfaultfd`
//!   (user-mode only), `keyctl`, `add-key`, `mount-missing` (`ENOENT`), `umount-missing`,
//!   `open-tree` (no clone), `fsopen-bogus` (`ENODEV`/`EPERM`), `unshare-none` (no flags),
//!   `setns-bad` (`EBADF`), `personality-query`, `personality-aslr`, `io-uring-setup`,
//!   `clone-process` (`clone(SIGCHLD)`), `clone-newuser`, `clone3`,
//!   `thread` (a thread started and joined), `x32` and `compat` (an x32 or a 32-bit `getpid`:
//!   the filter kills the process, which the parent sees as `SIGSYS`).

use std::io;

fn rc(r: libc::c_long) -> Result<(), i32> {
    if r < 0 {
        Err(io::Error::last_os_error().raw_os_error().unwrap_or(0))
    } else {
        Ok(())
    }
}

/// A child made by a process-creating call exits at once; the parent waits for it.
fn reap(pid: libc::c_long) -> Result<(), i32> {
    rc(pid)?;
    if pid == 0 {
        // SAFETY: the child ends here.
        unsafe { libc::_exit(0) };
    }
    let mut st = 0;
    // SAFETY: our own child.
    unsafe { libc::waitpid(pid as libc::pid_t, &mut st, 0) };
    Ok(())
}

fn num(s: &str) -> libc::c_long {
    s.parse().unwrap_or_else(|_| {
        eprintln!("fin-sandbox-probe: {s:?} is not a number");
        std::process::exit(2)
    })
}

/// `Some(result)` when `op` is one of these.
pub fn attempt(op: &str, a: &dyn Fn(usize) -> String) -> Option<Result<(), i32>> {
    // SAFETY: each arm is a raw call on valid arguments and our own descriptors.
    let r = unsafe {
        match op {
            "socket" => {
                let fam = num(&a(1)) as libc::c_int;
                let ty = num(&a(2)) as libc::c_int;
                let proto = a(3).parse::<libc::c_int>().unwrap_or(0);
                let s = libc::socket(fam, ty | libc::SOCK_CLOEXEC, proto);
                let out = rc(s.into());
                if s >= 0 {
                    libc::close(s);
                }
                out
            }
            "socketpair" => {
                let mut fds = [0; 2];
                let r = libc::socketpair(
                    libc::AF_UNIX,
                    libc::SOCK_STREAM | libc::SOCK_CLOEXEC,
                    0,
                    fds.as_mut_ptr(),
                );
                let out = rc(r.into());
                if r == 0 {
                    libc::close(fds[0]);
                    libc::close(fds[1]);
                }
                out
            }
            "sys" => sys(&a(1)),
            "stat" => {
                let path = std::ffi::CString::new(a(1)).unwrap_or_default();
                let mut st: libc::stat = std::mem::zeroed();
                rc(libc::lstat(path.as_ptr(), &mut st).into())
            }
            "netns-is" => {
                let mut st: libc::stat = std::mem::zeroed();
                rc(libc::stat(c"/proc/self/ns/net".as_ptr(), &mut st).into()).and_then(|()| {
                    if st.st_ino == num(&a(1)) as libc::ino_t {
                        Ok(())
                    } else {
                        Err(libc::EXDEV)
                    }
                })
            }
            _ => return None,
        }
    };
    Some(r)
}

unsafe fn sys(name: &str) -> Result<(), i32> {
    // SAFETY (for the whole function): raw calls with valid pointers and our own descriptors.
    unsafe {
        match name {
            "ptrace-traceme" => rc(libc::ptrace(libc::PTRACE_TRACEME, 0, 0, 0)),
            "pidfd-getfd-self" => {
                let pidfd = libc::syscall(libc::SYS_pidfd_open, libc::getpid(), 0);
                rc(pidfd)?;
                let fd = libc::syscall(libc::SYS_pidfd_getfd, pidfd, 1, 0);
                libc::close(pidfd as i32);
                rc(fd)?;
                libc::close(fd as i32);
                Ok(())
            }
            "process-vm-readv-self" => {
                let src = [7u8; 8];
                let mut dst = [0u8; 8];
                let local = libc::iovec {
                    iov_base: dst.as_mut_ptr().cast(),
                    iov_len: 8,
                };
                let remote = libc::iovec {
                    iov_base: src.as_ptr() as *mut _,
                    iov_len: 8,
                };
                let n = libc::process_vm_readv(libc::getpid(), &local, 1, &remote, 1, 0);
                rc(n as libc::c_long)
            }
            "bpf-bogus" => rc(libc::syscall(libc::SYS_bpf, 0xffff, 0, 0)),
            "perf-null" => rc(libc::syscall(libc::SYS_perf_event_open, 0, 0, -1, -1, 0)),
            "userfaultfd" => {
                // UFFD_USER_MODE_ONLY (1): allowed to unprivileged callers.
                let fd = libc::syscall(libc::SYS_userfaultfd, libc::O_CLOEXEC | 1);
                rc(fd)?;
                libc::close(fd as i32);
                Ok(())
            }
            // KEYCTL_GET_KEYRING_ID of the process keyring (-2), created if missing.
            "keyctl" => rc(libc::syscall(libc::SYS_keyctl, 0, -2, 1)),
            "add-key" => rc(libc::syscall(
                libc::SYS_add_key,
                c"user".as_ptr(),
                c"fin-probe".as_ptr(),
                c"x".as_ptr(),
                1,
                -2,
            )),
            "mount-missing" => rc(libc::mount(
                c"none".as_ptr(),
                c"/nonexistent/fin-probe".as_ptr(),
                c"tmpfs".as_ptr(),
                0,
                std::ptr::null(),
            )
            .into()),
            "umount-missing" => rc(libc::umount2(c"/nonexistent/fin-probe".as_ptr(), 0).into()),
            "open-tree" => {
                let fd = libc::syscall(
                    libc::SYS_open_tree,
                    libc::AT_FDCWD,
                    c"/".as_ptr(),
                    libc::O_CLOEXEC,
                );
                rc(fd)?;
                libc::close(fd as i32);
                Ok(())
            }
            "fsopen-bogus" => rc(libc::syscall(libc::SYS_fsopen, c"fin-no-such-fs".as_ptr(), 0)),
            "unshare-none" => rc(libc::unshare(0).into()),
            "setns-bad" => rc(libc::setns(-1, 0).into()),
            "personality-query" => rc(libc::personality(0xffff_ffff).into()),
            // PER_LINUX | ADDR_NO_RANDOMIZE.
            "personality-aslr" => rc(libc::personality(0x0004_0000).into()),
            "io-uring-setup" => {
                let mut params = [0u8; 120];
                let fd = libc::syscall(libc::SYS_io_uring_setup, 1, params.as_mut_ptr());
                rc(fd)?;
                libc::close(fd as i32);
                Ok(())
            }
            "clone-process" => reap(libc::syscall(
                libc::SYS_clone,
                libc::SIGCHLD,
                0,
                0,
                0,
                0,
            )),
            "clone-newuser" => reap(libc::syscall(
                libc::SYS_clone,
                libc::CLONE_NEWUSER | libc::SIGCHLD,
                0,
                0,
                0,
                0,
            )),
            "clone3" => {
                // struct clone_args with only exit_signal = SIGCHLD.
                let mut args = [0u64; 11];
                args[4] = libc::SIGCHLD as u64;
                reap(libc::syscall(
                    libc::SYS_clone3,
                    args.as_mut_ptr(),
                    std::mem::size_of_val(&args),
                ))
            }
            "thread" => std::thread::spawn(|| 7)
                .join()
                .map(|_| ())
                .map_err(|_| libc::EAGAIN),
            #[cfg(target_arch = "x86_64")]
            "x32" => rc(libc::syscall(0x4000_0000 | libc::SYS_getpid)),
            #[cfg(target_arch = "x86_64")]
            "compat" => {
                // `int 0x80` with the i386 number of getpid (20).
                let mut ret: i64 = 20;
                std::arch::asm!(
                    "int 0x80",
                    inout("rax") ret,
                    out("r8") _, out("r9") _, out("r10") _, out("r11") _,
                    options(nostack),
                );
                if ret < 0 { Err(-ret as i32) } else { Ok(()) }
            }
            other => {
                eprintln!("fin-sandbox-probe: unknown call {other:?}");
                std::process::exit(2)
            }
        }
    }
}
