//! The server's per-start secrets on Windows (owner decision 2026-11-28, #189 option B): a key
//! file granted through the server's logon SID alone, so the agent CLI tree, which runs as the
//! same user with that SID deny-only ([`super::restricted`]), cannot open it, while the user's
//! own processes in the same logon session (`fin` in a terminal) still read it.
//!
//! The DACL is protected (nothing inherited from `auth/`): the logon SID and `SYSTEM` full,
//! and `OWNER RIGHTS` read-control only, which replaces the owner's implicit `WRITE_DAC`: the
//! tree runs as the file's owner and could otherwise rewrite the DACL and then read it.
//!
//! What it leaves: a process of the user in another logon session (an SSH session, a
//! scheduled task) cannot read the key either; the tree may still delete or rename it through
//! `auth/`'s own grant (the next start writes a new one); and a process the tree reaches
//! outside its token (spec 7 §25.4) reads it as any process of the session does.

use std::io;
use std::path::Path;

use super::acl;
use super::sid::logon_sid;

/// The SDDL of a secret file of logon session `logon`.
pub fn sddl(logon: &str) -> String {
    format!("D:P(A;;FA;;;{logon})(A;;FA;;;SY)(A;;RC;;;OW)")
}

/// Gives `path` the secret DACL of this process's logon session. Call it on the file while it
/// is still empty, before the secret is written through a handle opened earlier.
pub fn protect(path: &Path) -> io::Result<()> {
    acl::set_sddl(path, &sddl(&logon_sid()?.string()))
}
