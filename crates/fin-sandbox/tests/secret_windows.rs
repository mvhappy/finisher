//! Server data the agent CLI tree may not open on Windows (owner decision 2026-11-28, #189
//! option (d)): `windows::secret::protect_server_data` gives the secret set (spec 7 §25.4: `auth/`
//! with every key, `secrets/`, the journal `events/`, the trace store `agent-traces/`, and the
//! files directly in server data: `control.db` with its audit log and SQLite's side files,
//! `settings.json`) a deny ACE for the tree's marker SID and an `OWNER RIGHTS` ACE. The tree's
//! token (`windows::restricted::token`) carries the marker among its restricting SIDs, so
//! Windows' second access check refuses it, persistently, whatever logon session either runs in.
//!
//! Proven with `AccessCheck` on both tokens, for read, write and `WRITE_DAC`, never by opening:
//! every protected file (and one created after the protection, as SQLite and the journal do)
//! is refused to the tree's token and granted to the server's own; the session's own folder
//! stays the tree's. Each entry of the set is under a path `agent_deny_read` denies.
#![cfg(windows)]

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use fin_sandbox::windows::sid::{current_user, wide};
use fin_sandbox::windows::{acl, restricted, secret};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    AccessCheck, DACL_SECURITY_INFORMATION, DuplicateToken, GENERIC_MAPPING,
    GROUP_SECURITY_INFORMATION, GetFileSecurityW, OWNER_SECURITY_INFORMATION, PRIVILEGE_SET,
    SecurityImpersonation,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

const FILE_MAPPING: GENERIC_MAPPING = GENERIC_MAPPING {
    GenericRead: 0x0012_0089,
    GenericWrite: 0x0012_0116,
    GenericExecute: 0x0012_00A0,
    GenericAll: 0x001F_01FF,
};
const READ: u32 = 0x0012_0089;
const WRITE: u32 = 0x0012_0116;
const WRITE_DAC: u32 = 0x0004_0000;

fn owned(h: HANDLE) -> OwnedHandle {
    assert!(!h.is_null(), "{}", std::io::Error::last_os_error());
    // SAFETY: a fresh handle we own.
    unsafe { OwnedHandle::from_raw_handle(h as _) }
}

/// An impersonation copy of `primary` (for `AccessCheck`).
fn impersonation(primary: &OwnedHandle) -> OwnedHandle {
    let mut dup: HANDLE = null_mut();
    // SAFETY: a primary token with TOKEN_DUPLICATE and a valid out-pointer.
    let ok = unsafe {
        DuplicateToken(
            primary.as_raw_handle() as HANDLE,
            SecurityImpersonation,
            &mut dup,
        )
    };
    assert_ne!(ok, 0, "DuplicateToken: {}", std::io::Error::last_os_error());
    owned(dup)
}

/// This process's own token: the server's.
fn own_token() -> OwnedHandle {
    let mut tok: HANDLE = null_mut();
    // SAFETY: the pseudo-handle of this process and a valid out-pointer.
    let ok = unsafe { OpenProcessToken(GetCurrentProcess(), 0x0002 | 0x0008, &mut tok) };
    assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
    impersonation(&owned(tok))
}

/// Whether `tok` is granted all of `want` on `path`.
fn granted(tok: &OwnedHandle, path: &Path, want: u32) -> bool {
    let si = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
    let p = wide(path);
    let mut len = 0u32;
    // SAFETY: a size query.
    unsafe { GetFileSecurityW(p.as_ptr(), si, null_mut(), 0, &mut len) };
    let mut sd = vec![0u64; (len as usize).div_ceil(8).max(1)];
    // SAFETY: a buffer of `len` bytes.
    let ok = unsafe { GetFileSecurityW(p.as_ptr(), si, sd.as_mut_ptr().cast(), len, &mut len) };
    assert_ne!(
        ok,
        0,
        "{}: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
    let mut privs = vec![0u64; 32];
    let mut privs_len = (privs.len() * 8) as u32;
    let (mut got, mut status) = (0u32, 0i32);
    // SAFETY: the descriptor read above, an impersonation token, buffers of the sizes given.
    let ok = unsafe {
        AccessCheck(
            sd.as_mut_ptr().cast(),
            tok.as_raw_handle() as HANDLE,
            want,
            &FILE_MAPPING,
            privs.as_mut_ptr().cast::<PRIVILEGE_SET>(),
            &mut privs_len,
            &mut got,
            &mut status,
        )
    };
    assert_ne!(ok, 0, "AccessCheck: {}", std::io::Error::last_os_error());
    status != 0 && got & want == want
}

/// Server data as `finisherd` lays it out (owner-only, protected), with the set and a session.
struct Server {
    _d: tempfile::TempDir,
    sd: PathBuf,
}

impl Server {
    fn new() -> Server {
        let _d = tempfile::tempdir().unwrap();
        let sd = _d.path().to_path_buf();
        let user = current_user().unwrap().string();
        acl::set_sddl(&sd, &format!("D:P(A;OICI;FA;;;{user})(A;OICI;FA;;;SY)")).unwrap();
        let s = Server { _d, sd };
        for f in SET {
            s.write(f);
        }
        s.write("agents/01S1/workspace/notes.txt");
        s
    }

    fn p(&self, rel: &str) -> PathBuf {
        self.sd.join(rel.replace('/', "\\"))
    }

    fn write(&self, rel: &str) -> PathBuf {
        let p = self.p(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, b"x").unwrap();
        p
    }
}

/// The files of the set (spec 7 §25.4), as server data holds them.
const SET: &[&str] = &[
    "auth/local.key",
    "auth/console.key",
    "auth/credential.master",
    "auth/approval.key",
    "secrets/vault.bin",
    "control.db",
    "control.db-wal",
    "settings.json",
    "events/0001.seg",
    "agent-traces/0001.seg",
];

/// Files made after the protection, as SQLite, the journal and a key rotation make them.
const LATER: &[&str] = &[
    "control.db-shm",
    "events/0002.seg",
    "agent-traces/p1/0001.seg",
    "auth/local.key.1.tmp",
];

#[test]
fn the_tree_cannot_open_the_secret_set_and_the_server_can() {
    let s = Server::new();
    secret::protect_server_data(&s.sd).unwrap();
    let later: Vec<PathBuf> = LATER.iter().map(|f| s.write(f)).collect();
    let tree = impersonation(&restricted::token().unwrap());
    let server = own_token();
    for p in SET.iter().map(|f| s.p(f)).chain(later) {
        for (want, what) in [(READ, "read"), (WRITE, "write"), (WRITE_DAC, "WRITE_DAC")] {
            assert!(
                !granted(&tree, &p, want),
                "ESCAPE: the tree's token may {what} {}",
                p.display()
            );
            if want != WRITE_DAC {
                assert!(
                    granted(&server, &p, want),
                    "the server may not {what} {}",
                    p.display()
                );
            }
        }
    }
    // The session's own folder stays the tree's.
    let own = s.p("agents/01S1/workspace/notes.txt");
    assert!(granted(&tree, &own, READ | WRITE), "{}", own.display());
    // Server data itself: the tree may not change it, add to it, or delete or rename in it
    // (it would strip the deny before SQLite's next file, or move `auth/` away).
    const DELETE_CHILD: u32 = 0x40;
    const ADD_FILE: u32 = 0x2;
    const ADD_SUBDIR: u32 = 0x4;
    for (want, what) in [
        (WRITE_DAC, "WRITE_DAC"),
        (DELETE_CHILD, "delete or rename an entry"),
        (ADD_FILE, "add a file"),
        (ADD_SUBDIR, "add a folder"),
    ] {
        assert!(
            !granted(&tree, &s.sd, want),
            "ESCAPE: the tree's token may {what} in server data"
        );
        assert!(granted(&server, &s.sd, want), "the server may not {what}");
    }
    // Idempotent: a second start adds no entry.
    let before: Vec<String> = [s.sd.clone(), s.p("auth"), s.p("events")]
        .iter()
        .map(|p| acl::sddl(p).unwrap())
        .collect();
    secret::protect_server_data(&s.sd).unwrap();
    let after: Vec<String> = [s.sd.clone(), s.p("auth"), s.p("events")]
        .iter()
        .map(|p| acl::sddl(p).unwrap())
        .collect();
    assert_eq!(before, after, "a second protection changed a DACL");
    assert!(!granted(&tree, &s.p("control.db"), READ));
    assert!(granted(&server, &s.p("control.db"), READ | WRITE));
}

#[test]
fn the_per_start_keys_need_the_logon_sid_too() {
    let s = Server::new();
    secret::protect_server_data(&s.sd).unwrap();
    let key = s.p("auth/local.key");
    secret::protect(&key).unwrap();
    let tree = impersonation(&restricted::token().unwrap());
    assert!(!granted(&tree, &key, READ));
    assert!(granted(&own_token(), &key, READ | WRITE));
}

#[test]
fn the_set_is_under_agent_deny_read() {
    use fin_sandbox::profile::agent_deny_read;
    let s = Server::new();
    let input: fin_sandbox::AgentInput = serde_json::from_value(serde_json::json!({
        "sessionId": "01S1", "mode": "draft", "harness": "claudeCode",
        "projectDir": s.p("project"), "workspaceDir": s.p("agents/01S1/workspace"),
        "sessionDir": s.p("agents/01S1"), "serverData": s.sd, "home": s.p("home"),
        "libraryRoots": [], "toolchains": []
    }))
    .unwrap();
    let denied = agent_deny_read(fin_sandbox::Os::Windows, &input).unwrap();
    for p in secret::server_data_set(&s.sd) {
        assert!(
            denied.iter().any(|d| p.starts_with(d)),
            "{} is not under agent_deny_read: {denied:?}",
            p.display()
        );
    }
}

/// A journal's folder (`events/`, `agent-traces/`) is not made when it is missing (recording off
/// leaves no `events/`), and one that is a file does not fail the start: the journal reports it
/// (#228).
#[test]
fn a_journal_folder_is_neither_made_nor_required() {
    let s = Server::new();
    std::fs::remove_dir_all(s.p("events")).unwrap();
    std::fs::remove_dir_all(s.p("agent-traces")).unwrap();
    secret::protect_server_data(&s.sd).unwrap();
    assert!(!s.p("events").exists(), "events/ was made");
    assert!(!s.p("agent-traces").exists(), "agent-traces/ was made");
    std::fs::write(s.p("events"), b"not a directory").unwrap();
    secret::protect_server_data(&s.sd).unwrap();
    assert!(s.p("events").is_file());
    // The folders made before the journal still are.
    std::fs::remove_dir_all(s.p("secrets")).unwrap();
    secret::protect_server_data(&s.sd).unwrap();
    assert!(s.p("secrets").is_dir());
}
