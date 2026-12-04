//! Tests of the Windows [`super`] spawn: placement before resume, stdio round trips, batch
//! scripts.

use std::ffi::OsString;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, SuspendThread};

use super::super::owned;
use super::*;

/// A fresh path in the temp dir, not created.
fn marker() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("fin-tree-{}-{n}.marker", std::process::id()))
}

/// `cmd.exe` whose first act is creating `marker`.
fn writes(marker: &Path) -> TreeCommand {
    let env = std::env::var_os("SystemRoot")
        .map(|root| (OsString::from("SystemRoot"), root))
        .into_iter()
        .collect();
    let mut args: Vec<OsString> = ["/d", "/c", "copy", "nul"].map(OsString::from).into();
    args.push(marker.as_os_str().to_owned());
    TreeCommand {
        program: system_dir().unwrap().join("cmd.exe"),
        args,
        env,
        cwd: std::env::temp_dir(),
    }
}

/// A duplicate of the suspended child's process handle, to observe it after the spawn.
fn keep(sp: &Suspended) -> OwnedHandle {
    let mut out: HANDLE = std::ptr::null_mut();
    // SAFETY: duplicates our child's handle within our own process.
    check(unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            sp.process(),
            GetCurrentProcess(),
            &mut out,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    })
    .unwrap();
    owned(out).unwrap()
}

/// The process ended within 5 s, terminated by us.
fn assert_terminated(h: &OwnedHandle) {
    // SAFETY: a process handle we own.
    let waited = unsafe { WaitForSingleObject(raw(h), 5_000) };
    assert_eq!(waited, WAIT_OBJECT_0, "the child still runs");
    let mut code = 0u32;
    // SAFETY: as above; `code` is a valid out-pointer.
    check(unsafe { GetExitCodeProcess(raw(h), &mut code) }).unwrap();
    assert_eq!(code, KILLED_EXIT_CODE);
}

/// The child's first act (creating the marker) has not happened while it waits to be placed;
/// it happens once it is in the Job and resumed.
#[test]
fn nothing_runs_before_the_child_is_in_its_job() {
    let m = marker();
    let (mut child, os) = spawn_with(&writes(&m), |job, sp| {
        std::thread::sleep(Duration::from_millis(500));
        assert!(!m.exists(), "the suspended child ran");
        jobapi::assign(job, sp.process())
    })
    .unwrap();
    assert!(jobapi::in_job(raw(&child.process), &os.job));
    assert_eq!(child.wait().unwrap().code(), Some(0));
    assert!(m.exists(), "the resumed child did not run");
    let _ = std::fs::remove_file(&m);
}

/// A failed placement terminates the child and waits for it; it is never resumed.
#[test]
fn a_failed_placement_ends_the_child_unresumed() {
    let m = marker();
    let mut kept = None;
    let r = spawn_with(&writes(&m), |_job, sp| {
        kept = Some(keep(sp));
        Err(io::Error::other("placement refused"))
    });
    assert_eq!(r.err().unwrap().to_string(), "placement refused");
    assert_terminated(kept.as_ref().unwrap());
    assert!(!m.exists(), "the child ran");
}

/// A primary thread suspended more than once is not resumed into running code: the spawn
/// fails and the child is terminated.
#[test]
fn a_suspend_count_other_than_one_is_an_error() {
    let m = marker();
    let mut kept = None;
    let r = spawn_with(&writes(&m), |job, sp| {
        kept = Some(keep(sp));
        // SAFETY: our suspended child's primary thread.
        assert_eq!(unsafe { SuspendThread(raw(&sp.thread)) }, 1);
        jobapi::assign(job, sp.process())
    });
    let e = r.err().expect("a doubly suspended child is refused");
    assert!(e.to_string().contains("suspend count 2"), "{e}");
    assert_terminated(kept.as_ref().unwrap());
    assert!(!m.exists(), "the child ran");
}

/// What a Windows program needs from the environment: `SystemRoot` and `Path`.
fn base_env() -> Vec<(OsString, OsString)> {
    ["SystemRoot", "Path"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(|v| (OsString::from(*k), v)))
        .collect()
}

/// A thread reading `r` by lines; `None` once it reaches EOF.
fn lines_of(r: impl std::io::Read + Send + 'static) -> std::sync::mpsc::Receiver<Option<String>> {
    use std::io::BufRead as _;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut r = std::io::BufReader::new(r);
        loop {
            let mut line = String::new();
            let got = match r.read_line(&mut line) {
                Ok(0) | Err(_) => None,
                Ok(_) => Some(line.trim_end().to_owned()),
            };
            let end = got.is_none();
            if tx.send(got).is_err() || end {
                return;
            }
        }
    });
    rx
}

/// Reads lines until `want`, each within 10 s. A line may carry a prefix: libtest's pretty
/// output writes `test <name> ... ` with no newline before it runs a helper test.
fn wait_for(rx: &std::sync::mpsc::Receiver<Option<String>>, want: &str) {
    loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Some(line)) if line.trim_end_matches('\r').ends_with(want) => return,
            Ok(Some(_)) => {}
            Ok(None) => panic!("EOF before {want:?}"),
            Err(e) => panic!("no {want:?} within 10 s: {e}"),
        }
    }
}

/// The libtest arguments that run exactly `test` (a helper of this module) in a child.
fn helper_args(test: &str) -> Vec<OsString> {
    [
        format!("windows::tree::tests::{test}").as_str(),
        "--exact",
        "--nocapture",
        "--quiet",
        "--test-threads=1",
    ]
    .map(OsString::from)
    .into()
}

/// The echo helper [`stdio_round_trips_and_ends_in_eof`] runs (this test binary, filtered to
/// this test): with `FIN_TREE_ECHO` set it starts a fresh line, then answers each stdin line
/// (CR LF or LF) with `echo:<line>`, flushed, until stdin's EOF. Without it it does nothing.
#[test]
fn echo_helper() {
    use std::io::{BufRead as _, Write as _};
    if std::env::var_os("FIN_TREE_ECHO").is_none() {
        return;
    }
    let mut out = std::io::stdout().lock();
    writeln!(out).unwrap();
    out.flush().unwrap();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        writeln!(out, "echo:{}", line.trim_end_matches('\r')).unwrap();
        out.flush().unwrap();
    }
}

/// Request and answer alternate through the tree's pipes (as a warm plugin's do), stdin's EOF
/// reaches the child, and its exit closes stdout (EOF) with its exit code.
#[test]
fn stdio_round_trips_and_ends_in_eof() {
    use std::io::Write as _;
    let mut env = base_env();
    env.push(("FIN_TREE_ECHO".into(), "1".into()));
    let cmd = TreeCommand {
        program: std::env::current_exe().unwrap(),
        args: helper_args("echo_helper"),
        env,
        cwd: std::env::temp_dir(),
    };
    let mut tree = crate::ProcessTree::spawn(&cmd).unwrap();
    let mut stdin = tree.take_stdin().unwrap();
    let out = lines_of(tree.take_stdout().unwrap());
    let _err = lines_of(tree.take_stderr().unwrap());
    for word in ["one", "two", "three"] {
        writeln!(stdin, "{word}").unwrap();
        stdin.flush().unwrap();
        wait_for(&out, &format!("echo:{word}"));
    }
    drop(stdin);
    loop {
        match out.recv_timeout(Duration::from_secs(10)) {
            Ok(None) => break,
            Ok(Some(_)) => {}
            Err(e) => panic!("stdout did not reach EOF within 10 s of stdin's: {e}"),
        }
    }
    let until = std::time::Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(s) = tree.try_wait().unwrap() {
            break s;
        }
        assert!(std::time::Instant::now() < until, "the helper did not exit");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.code(), Some(0));
}

/// A batch script in a folder with spaces and parentheses runs, and each argument reaches it
/// whole (`%~1` keeps the text after `=`).
#[test]
fn a_batch_script_in_a_spaced_folder_gets_its_arguments_whole() {
    let dir = std::env::temp_dir().join(format!("fin tree (qa) {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("args.cmd");
    std::fs::write(&script, "@echo off\r\necho [%~1] [%~2]\r\n").unwrap();
    let cmd = TreeCommand {
        program: script,
        args: vec![r"--allow-fs-read=C:\pkg".into(), "a b".into()],
        env: base_env(),
        cwd: std::env::temp_dir(),
    };
    let mut tree = crate::ProcessTree::spawn(&cmd).unwrap();
    drop(tree.take_stdin());
    let out = lines_of(tree.take_stdout().unwrap());
    wait_for(&out, r"[--allow-fs-read=C:\pkg] [a b]");
    drop(tree);
    let _ = std::fs::remove_dir_all(&dir);
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn FreeConsole() -> i32;
    fn GetStdHandle(which: u32) -> HANDLE;
    fn GetConsoleWindow() -> HANDLE;
    fn GetConsoleProcessList(ids: *mut u32, count: u32) -> u32;
}

/// `STD_OUTPUT_HANDLE` and `STD_ERROR_HANDLE` ((DWORD)-11 and (DWORD)-12).
const STD_OUTPUT: u32 = -11i32 as u32;
const STD_ERROR: u32 = -12i32 as u32;
/// [`close_stdout_helper`]'s exit codes when a step fails: never confused with a hang.
const FREE_CONSOLE_FAILED: i32 = 71;
const CLOSE_HANDLE_FAILED: i32 = 72;
/// More than one handle in the helper names one of its standard pipes.
const EXTRA_COPIES: i32 = 73;
const STD_INPUT: u32 = -10i32 as u32;

/// The helper's console: its window and the processes attached to it.
fn console_report() -> String {
    // SAFETY: no arguments.
    let window = unsafe { GetConsoleWindow() };
    let mut ids = [0u32; 16];
    // SAFETY: `ids` holds 16 entries.
    let n = unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) };
    let shown = &ids[..(n as usize).min(ids.len())];
    format!("console window {window:?}, attached processes {shown:?} (count {n})")
}

/// The name of the pipe or file behind `h` (`GetFileInformationByHandleEx`), or the error.
fn handle_name(h: HANDLE) -> String {
    use windows_sys::Win32::Storage::FileSystem::{FileNameInfo, GetFileInformationByHandleEx};
    let mut buf = [0u32; 260];
    // SAFETY: `buf` is 4-byte aligned and large enough for a FILE_NAME_INFO with a name.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            h,
            FileNameInfo,
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
        )
    };
    if ok == 0 {
        return format!("? ({})", io::Error::last_os_error());
    }
    let bytes = (buf[0] as usize).min(size_of_val(&buf) - 4);
    // SAFETY: FILE_NAME_INFO's name follows its 4-byte length, `bytes` of UTF-16.
    let name = unsafe { std::slice::from_raw_parts(buf.as_ptr().add(1).cast::<u16>(), bytes / 2) };
    String::from_utf16_lossy(name)
}

/// Every handle value from 4 to 0x2000 that is a pipe named `name` in this process, with
/// whether it is `std` (the standard output handle): a second copy of the stdout write end shows
/// up here. Only pipes are asked their name (a name query on other kinds can block).
fn handles_naming(name: &str, std: HANDLE) -> Vec<String> {
    use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
    (4usize..=0x2000)
        .step_by(4)
        .filter_map(|v| {
            let h = v as HANDLE;
            // SAFETY: a type query of a handle value; an invalid one answers unknown.
            let pipe = unsafe { GetFileType(h) } == FILE_TYPE_PIPE;
            (pipe && handle_name(h) == name).then(|| format!("{h:?} (std: {})", h == std))
        })
        .collect()
}

/// The helper [`a_live_child_closing_stdout_ends_it_in_eof`] runs: with
/// `FIN_TREE_CLOSE_STDOUT` set it leaves its console, closes its stdout handle (`CloseHandle` on
/// the standard output handle, not a C runtime descriptor) and sleeps. Without it it does
/// nothing. Leaving the console ends its hidden console's `conhost.exe` (it is the only client),
/// which may hold copies of its standard handles (see the module docs of [`super`]); its own
/// handle is then the last copy. Every step is reported on its stderr (the handles, the pipes
/// behind them, every handle in this process naming the stdout pipe before and after the close,
/// the console before and after), and a failed `FreeConsole` or `CloseHandle` exits
/// [`FREE_CONSOLE_FAILED`] or [`CLOSE_HANDLE_FAILED`]. Before the close it checks that each
/// standard pipe has exactly one handle naming it here (an inherited second copy would hold the
/// pipe open), and exits [`EXTRA_COPIES`] if not.
#[test]
fn close_stdout_helper() {
    use std::io::Write as _;
    if std::env::var_os("FIN_TREE_CLOSE_STDOUT").is_none() {
        return;
    }
    std::io::stdout().lock().flush().unwrap();
    // SAFETY: plain queries of this process's standard handles.
    let (out, err) = unsafe { (GetStdHandle(STD_OUTPUT), GetStdHandle(STD_ERROR)) };
    eprintln!(
        "diag: stdout {out:?} = {}, stderr {err:?} = {}, same handle: {}",
        handle_name(out),
        handle_name(err),
        out == err
    );
    let pipe = handle_name(out);
    eprintln!(
        "diag: handles naming the stdout pipe: {:?}",
        handles_naming(&pipe, out)
    );
    // Exactly one copy of each standard pipe's end: the standard handle Windows duplicated in.
    // SAFETY: a plain query of this process's standard input handle.
    let input = unsafe { GetStdHandle(STD_INPUT) };
    for (which, h) in [("stdin", input), ("stdout", out), ("stderr", err)] {
        let name = handle_name(h);
        if name.starts_with('?') {
            continue; // stdin's pipe may already be broken (the test drops its end)
        }
        let copies = handles_naming(&name, h);
        if copies.len() != 1 {
            eprintln!("diag: {which} has {} copies: {copies:?}", copies.len());
            std::process::exit(EXTRA_COPIES);
        }
    }
    eprintln!("diag: before FreeConsole: {}", console_report());
    // SAFETY: detaches this process from its console; nothing here uses the console after.
    if unsafe { FreeConsole() } == 0 {
        eprintln!("diag: FreeConsole failed: {}", io::Error::last_os_error());
        std::process::exit(FREE_CONSOLE_FAILED);
    }
    eprintln!("diag: after FreeConsole: {}", console_report());
    // SAFETY: the process's standard output handle, closed once; nothing writes to it after.
    if unsafe { windows_sys::Win32::Foundation::CloseHandle(out) } == 0 {
        eprintln!(
            "diag: CloseHandle(stdout) failed: {}",
            io::Error::last_os_error()
        );
        std::process::exit(CLOSE_HANDLE_FAILED);
    }
    eprintln!(
        "diag: stdout closed; handles still naming its pipe: {:?}",
        handles_naming(&pipe, out)
    );
    std::thread::sleep(Duration::from_secs(2));
    eprintln!("diag: 2 s after the close: {}", console_report());
    std::thread::sleep(Duration::from_secs(28));
}

/// What the helper reported on stderr so far, its exit, and the tree's live processes.
fn helper_report(
    err: &std::sync::mpsc::Receiver<Option<String>>,
    tree: &mut crate::ProcessTree,
) -> String {
    let lines: Vec<String> = err.try_iter().flatten().collect();
    let exit = match tree.try_wait() {
        Ok(Some(s)) => match s.code() {
            Some(FREE_CONSOLE_FAILED) => "exited: FreeConsole failed".to_owned(),
            Some(CLOSE_HANDLE_FAILED) => "exited: CloseHandle failed".to_owned(),
            Some(EXTRA_COPIES) => "exited: a standard pipe has more than one copy".to_owned(),
            code => format!("exited {code:?}"),
        },
        Ok(None) => "running".to_owned(),
        Err(e) => format!("unknown ({e})"),
    };
    format!(
        "helper {exit}; its stderr: {lines:#?}; the tree's processes: {:?}",
        tree.os_processes()
    )
}

/// A child that closes its only copy of the stdout write end (having left its console, whose
/// host holds copies too) ends our stdout in EOF while it still runs: no other copy exists (none
/// in this process, none left in the broker). A failure carries the helper's report.
#[test]
fn a_live_child_closing_stdout_ends_it_in_eof() {
    let mut env = base_env();
    env.push(("FIN_TREE_CLOSE_STDOUT".into(), "1".into()));
    let cmd = TreeCommand {
        program: std::env::current_exe().unwrap(),
        args: helper_args("close_stdout_helper"),
        env,
        cwd: std::env::temp_dir(),
    };
    let mut tree = crate::ProcessTree::spawn(&cmd).unwrap();
    drop(tree.take_stdin());
    let out = lines_of(tree.take_stdout().unwrap());
    let err = lines_of(tree.take_stderr().unwrap());
    loop {
        match out.recv_timeout(Duration::from_secs(10)) {
            Ok(None) => break,
            Ok(Some(_)) => {}
            Err(e) => {
                let report = helper_report(&err, &mut tree);
                let _ = tree.kill();
                panic!("stdout did not reach EOF within 10 s of its close ({e}): {report}");
            }
        }
    }
    if tree.try_wait().unwrap().is_some() {
        std::thread::sleep(Duration::from_millis(200));
        panic!(
            "EOF came only with the exit: {}",
            helper_report(&err, &mut tree)
        );
    }
    tree.kill().unwrap();
}

/// `cmd.exe /d /c <args>` with the base environment.
fn cmd_exe(args: &[&str]) -> TreeCommand {
    TreeCommand {
        program: system_dir().unwrap().join("cmd.exe"),
        args: args.iter().map(OsString::from).collect(),
        env: base_env(),
        cwd: std::env::temp_dir(),
    }
}

/// Decision 10's rule for trees: while `std::process::Command`s are spawned on another thread
/// (std creates every child with `bInheritHandles`, so each inherits whatever is inheritable in
/// this process at that moment), a tree child that exits ends its stdout at once. A leaked copy
/// of its write end would hold the pipe open for as long as the std child (5 s) lives.
#[test]
fn concurrent_std_spawns_inherit_no_tree_pipe() {
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&stop);
    let ping = system_dir().unwrap().join("ping.exe");
    let spawner = std::thread::spawn(move || {
        let mut kids = Vec::new();
        while !stopping.load(Ordering::Relaxed) {
            if let Ok(c) = Command::new(&ping)
                .args(["-n", "6", "127.0.0.1"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                kids.push(c);
            }
            if kids.len() >= 32 {
                for mut k in kids.drain(..) {
                    let _ = k.kill();
                    let _ = k.wait();
                }
            }
        }
        for mut k in kids {
            let _ = k.kill();
            let _ = k.wait();
        }
    });
    let result = std::panic::catch_unwind(|| {
        for i in 0..40 {
            let mut tree = crate::ProcessTree::spawn(&cmd_exe(&["/d", "/c", "echo", "x"])).unwrap();
            drop(tree.take_stdin());
            let out = lines_of(tree.take_stdout().unwrap());
            let _err = lines_of(tree.take_stderr().unwrap());
            loop {
                match out.recv_timeout(Duration::from_secs(3)) {
                    Ok(None) => break,
                    Ok(Some(_)) => {}
                    Err(_) => panic!("spawn {i}: stdout held open past the child's exit"),
                }
            }
        }
    });
    stop.store(true, Ordering::Relaxed);
    spawner.join().unwrap();
    if let Err(p) = result {
        std::panic::resume_unwind(p);
    }
}

/// The broker keeps none of the ends it passes on: its handle count is the same after many
/// spawns (each puts three copies in it and closes them after `CreateProcessW`).
#[test]
fn the_broker_keeps_no_copy_of_a_spawns_ends() {
    let run = || {
        let mut tree = crate::ProcessTree::spawn(&cmd_exe(&["/d", "/c", "exit", "0"])).unwrap();
        tree.kill().unwrap();
    };
    run();
    let broker = &shared().unwrap().broker;
    let before = broker.handle_count().expect("a broker");
    for _ in 0..20 {
        run();
    }
    let after = broker.handle_count().expect("a broker");
    assert_eq!(
        before, after,
        "the broker's handle count grew over 20 spawns"
    );
}
