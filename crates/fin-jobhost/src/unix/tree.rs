//! [`crate::ProcessTree`] on Unix: a new process group, an exit observed without reaping, and a
//! group kill while the leader is still unreaped.

use std::io;
use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
use std::process::{Command, ExitStatus, Stdio};

use super::{kill_pgid, retry};
use crate::tree::TreeCommand;

pub(crate) type Child = std::process::Child;

/// Nothing beyond the child: its pid is the group id while it is unreaped.
pub(crate) struct OsTree;

pub(crate) fn spawn(cmd: &TreeCommand) -> io::Result<(Child, OsTree)> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args)
        .env_clear()
        .envs(cmd.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&cmd.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    spawn_command(&mut c)
}

/// Spawns `cmd` (its stdio as the caller set it) leading a new process group.
pub(crate) fn spawn_command(cmd: &mut Command) -> io::Result<(Child, OsTree)> {
    cmd.process_group(0);
    Ok((cmd.spawn()?, OsTree))
}

/// `waitid(P_PID, pid, WEXITED | WNOWAIT | WNOHANG)` on our own unreaped child: its status once
/// it exited, leaving it a zombie.
pub(crate) fn peek_exit(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    // SAFETY: a zeroed siginfo_t is a valid out-buffer for waitid.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    // SAFETY: waits on our own child by pid, without reaping it; `info` outlives the call.
    retry(|| unsafe {
        libc::waitid(
            libc::P_PID,
            child.id() as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOWAIT | libc::WNOHANG,
        )
    })?;
    // WNOHANG with no exit leaves the zeroed `si_pid`.
    #[cfg(target_os = "linux")]
    // SAFETY: waitid filled a SIGCHLD siginfo, or left it zeroed.
    let (pid, status) = unsafe { (info.si_pid(), info.si_status()) };
    #[cfg(not(target_os = "linux"))]
    let (pid, status) = (info.si_pid, info.si_status);
    if pid == 0 {
        return Ok(None);
    }
    // As `waitpid` would encode it.
    let raw = match info.si_code {
        libc::CLD_EXITED => (status & 0xff) << 8,
        libc::CLD_DUMPED => (status & 0x7f) | 0x80,
        _ => status & 0x7f,
    };
    Ok(Some(ExitStatus::from_raw(raw)))
}

/// Someone else reaped the child: its pid may already be another process's.
pub(crate) fn is_lost(e: &io::Error) -> bool {
    e.raw_os_error() == Some(libc::ECHILD)
}

/// `SIGKILL`s the whole group; the caller has not reaped the leader, so the group id is its.
pub(crate) fn kill_tree(_os: &OsTree, child: &Child) -> io::Result<()> {
    let pgid = i32::try_from(child.id()).map_err(io::Error::other)?;
    kill_pgid(pgid)
}
