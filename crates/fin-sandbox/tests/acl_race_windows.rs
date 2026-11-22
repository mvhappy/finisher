//! DACL writes racing on one file (#454): grants and revokes by threads of this process and by
//! two child processes at once, the way two servers' ACL brokers (or parallel test workers)
//! grant on a shared file such as the runtime. Every grant must stay, once (no lost ACE, no
//! duplicate), and no call may fail (`GetNamedSecurityInfoW` error 122 before the fix). One
//! thread also grants and revokes an inheriting entry on the parent, which rewrites the file's
//! inherited entries while the others write its explicit ones.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Barrier};

use fin_sandbox::windows::acl;
use fin_sandbox::windows::capability::capability_sid;
use fin_sandbox::windows::sid::Sid;

const ROUNDS: usize = 150;
/// Entries the file starts with: a large descriptor widens each read-modify-write.
const PREFILL: usize = 300;
const THREADS: usize = 6;
const FILE_ENV: &str = "FIN_TEST_ACL_RACE_FILE";
const ID_ENV: &str = "FIN_TEST_ACL_RACE_ID";

fn sid_of(who: &str) -> String {
    capability_sid(&format!("finisher-test-race-{who}"))
}

/// Grants `who`'s SID on `file` `ROUNDS` times; `churn` revokes before each grant.
fn hammer(file: &Path, who: &str, churn: bool) {
    let sid = Sid::parse(&sid_of(who)).unwrap();
    for _ in 0..ROUNDS {
        if churn {
            acl::revoke(file, &sid).unwrap();
        }
        acl::grant(file, &sid, acl::READ, false).unwrap();
    }
}

/// The explicit ACEs of `sid` in `path`'s DACL (SDDL `(type;flags;rights;;;sid)`).
fn explicit(path: &Path, sid: &str) -> usize {
    acl::sddl(path)
        .unwrap()
        .split('(')
        .filter_map(|ace| ace.split(')').next())
        .map(|ace| ace.split(';').collect::<Vec<_>>())
        .filter(|f| f.len() == 6 && f[5] == sid && !f[1].contains("ID"))
        .count()
}

#[test]
fn race_child() {
    // A child of `racing_grants_lose_no_entry`; nothing to do when run on its own.
    let (Ok(file), Ok(id)) = (std::env::var(FILE_ENV), std::env::var(ID_ENV)) else {
        return;
    };
    hammer(Path::new(&file), &format!("child-{id}"), false);
}

#[test]
fn racing_grants_lose_no_entry() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("shared");
    std::fs::create_dir(&dir).unwrap();
    let file: PathBuf = dir.join("runtime.exe");
    std::fs::write(&file, b"x").unwrap();
    for i in 0..PREFILL {
        let other = Sid::parse(&sid_of(&format!("fill{i}"))).unwrap();
        acl::grant(&file, &other, acl::READ, false).unwrap();
    }

    let exe = std::env::current_exe().unwrap();
    let children: Vec<_> = (0..2)
        .map(|k| {
            Command::new(&exe)
                .args(["--exact", "race_child", "--nocapture", "--test-threads=1"])
                .env(FILE_ENV, &file)
                .env(ID_ENV, k.to_string())
                .spawn()
                .unwrap()
        })
        .collect();
    // The hammering threads, the parent-directory thread and this one.
    let start = Arc::new(Barrier::new(THREADS + 2));
    let mut threads: Vec<_> = (0..THREADS)
        .map(|t| {
            let (file, start) = (file.clone(), start.clone());
            std::thread::spawn(move || {
                start.wait();
                hammer(&file, &format!("t{t}"), t == 0);
            })
        })
        .collect();
    let parent = Sid::parse(&sid_of("parent")).unwrap();
    threads.push({
        let (dir, start) = (dir.clone(), start.clone());
        std::thread::spawn(move || {
            start.wait();
            for _ in 0..ROUNDS / 4 {
                acl::grant(&dir, &parent, acl::READ, true).unwrap();
                acl::revoke(&dir, &parent).unwrap();
            }
        })
    });
    start.wait();
    for t in threads {
        t.join().unwrap();
    }
    for mut c in children {
        assert!(c.wait().unwrap().success(), "a child's grants failed");
    }
    let mut who: Vec<String> = (0..THREADS).map(|t| format!("t{t}")).collect();
    who.extend((0..2).map(|k| format!("child-{k}")));
    for w in who {
        assert_eq!(
            explicit(&file, &sid_of(&w)),
            1,
            "{w}: {}",
            acl::sddl(&file).unwrap()
        );
    }
    assert_eq!(explicit(&dir, &sid_of("parent")), 0);
}
