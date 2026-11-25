//! Files by named handle (plugin protocol 1.0, arch D46, #312): the roots read from the spawn
//! environment (`FIN_PLUGIN_ROOT_*`), `Host::open`/`list`/`remove` and their refusals, and the
//! job files (`in`/`out`) by handle. The TypeScript SDK's `roots.ts` answers the same table.

mod support;

use std::path::Path;
use std::thread::JoinHandle;

use fin_jobs::worker::Channel;
use fin_jobs::{Limits, StartJob, WorkerMsg};
use fin_plugin_sdk::prelude::*;
use fin_plugin_sdk::roots::{EntryKind, FileMode, Roots};
use fin_plugin_sdk::runtime;
use support::*;

#[derive(Default)]
struct Fs;

impl Plugin for Fs {
    fn command(&mut self, host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        let ops = call.args["ops"].as_array().cloned().unwrap_or_default();
        let out: Vec<Value> = ops
            .iter()
            .map(|op| match run(host, op) {
                Ok(v) => json!({ "ok": v }),
                Err(e) => json!({ "code": e.code, "details": e.details }),
            })
            .collect();
        Ok(CommandOut::Data { value: json!(out) })
    }
}

fn mode(s: &str) -> FileMode {
    match s {
        "read" => FileMode::Read,
        "readWrite" => FileMode::ReadWrite,
        _ => FileMode::Write,
    }
}

/// One file operation of the `fs` command's script.
fn run(host: &Host, op: &Value) -> Result<Value, PluginError> {
    let s = |k: &str| op[k].as_str().unwrap_or("").to_owned();
    let (handle, path) = (s("handle"), s("path"));
    match s("op").as_str() {
        "read" => {
            let mut f = host.open(&handle, &path, FileMode::Read)?;
            Ok(json!(String::from_utf8_lossy(&f.read_all()?)))
        }
        "write" => {
            let mut f = host.open(&handle, &path, mode(&s("mode")))?;
            f.write_at(op["at"].as_u64().unwrap_or(0), s("text").as_bytes())?;
            Ok(json!(f.size()?))
        }
        "readBack" => {
            let mut f = host.open(&handle, &path, FileMode::Write)?;
            f.read_all().map(|_| Value::Null)
        }
        "writeReadOnly" => {
            let mut f = host.open(&handle, &path, FileMode::Read)?;
            f.write_at(0, b"x").map(|()| Value::Null)
        }
        "list" => Ok(json!(
            host.list(&handle, &path)?
                .iter()
                .map(|e| {
                    let kind = match e.kind {
                        EntryKind::File => "file",
                        EntryKind::Dir => "dir",
                        EntryKind::Link => "link",
                        EntryKind::Other => "other",
                    };
                    format!("{}:{kind}", e.name)
                })
                .collect::<Vec<_>>()
        )),
        "remove" => host.remove(&handle, &path).map(|()| Value::Null),
        "input" => {
            let bytes = host.input(&s("name"), op["cap"].as_u64().unwrap_or(64))?;
            Ok(json!(String::from_utf8_lossy(&bytes)))
        }
        "output" => {
            let chunks: Vec<String> = match op["chunks"].as_array() {
                Some(c) => c.iter().map(|c| c.as_str().unwrap().to_owned()).collect(),
                None => vec![s("text")],
            };
            let total: usize = chunks.iter().map(String::len).sum();
            let declared = op["declared"].as_u64().unwrap_or(total as u64);
            let mut o = host.output(&s("name"), declared)?;
            for c in &chunks {
                o.write_all(c.as_bytes())?;
            }
            o.finish().map(|()| Value::Null)
        }
        "files" => Ok(json!(host.files())),
        other => panic!("no op {other}"),
    }
}

fn start(roots: Roots) -> (FakeHost, JoinHandle<i32>) {
    let (in_r, in_w) = std::io::pipe().unwrap();
    let (out_r, out_w) = std::io::pipe().unwrap();
    let chan = Channel {
        input: Box::new(in_r),
        output: Box::new(out_w),
        hard_exit: false,
        self_sandbox: None,
        pid: 7,
    };
    let run = std::thread::spawn(move || runtime::run_on_with::<Fs>(chan, false, roots));
    (FakeHost::new(Box::new(in_w), Box::new(out_r)), run)
}

/// Runs the `fs` script `ops` as one cold job whose context lists `handles` and whose
/// plugin-facing `start` carries `files`; the answer to each op.
fn script(roots: Roots, handles: Value, files: Value, ops: Value) -> Vec<Value> {
    let mut ctx = serde_json::to_value(context()).unwrap();
    ctx["handles"] = handles;
    let job = StartJob {
        id: "j1".into(),
        kind: "plugin.command".into(),
        kind_version: 1,
        params: json!({ "command": "fs", "args": { "ops": ops }, "project": "p1", "branch": "main", "rev": 1 }),
        checkpoint: None,
        attempt: 1,
        extra: Some(ctx),
    };
    let (mut host, run) = start(roots);
    host.hello();
    host.send_type(
        "start",
        json!({ "job": job, "limits": Limits::default(), "files": files }),
    );
    let (m, _) = host.serve(unanswered);
    assert_eq!(run.join().unwrap(), 0);
    match m {
        WorkerMsg::Result { value, .. } => value["value"].as_array().expect("data").clone(),
        m => panic!("a result, got {m:?}"),
    }
}

fn ok(v: Value) -> Value {
    json!({ "ok": v })
}

fn err(code: &str, details: Value) -> Value {
    json!({ "code": code, "details": details })
}

fn env(pairs: &[(&str, &Path)]) -> Roots {
    Roots::from_env(pairs.iter().map(|(k, v)| (k.to_string(), v.to_path_buf())))
}

/// The job host's projection (`fin-jobs`, which may not depend on `fin-plugin-api`) holds a
/// file's path to the SDKs' relative-path limit: one value, checked here where both are seen.
#[test]
fn the_projection_path_limit_matches_the_rule() {
    assert_eq!(
        fin_jobs::plugin_wire::PLUGIN_MAX_PATH_BYTES,
        fin_plugin_api::protocol::handles::MAX_PATH_BYTES
    );
}

#[test]
fn roots_come_from_the_spawn_environment() {
    let roots = Roots::from_env([
        ("FIN_PLUGIN_ROOT_PKG", "/p"),
        ("FIN_PLUGIN_ROOT_MODEL_6D", "/m"),
        // Not a root variable: lower-case hex, an id on a bare scheme, an unknown scheme, odd
        // hex, an id outside the grammar, and the rest of the environment.
        ("FIN_PLUGIN_ROOT_MODEL_6d", "/x"),
        ("FIN_PLUGIN_ROOT_PKG_00", "/x"),
        ("FIN_PLUGIN_ROOT_BOGUS", "/x"),
        ("FIN_PLUGIN_ROOT_MODEL_6", "/x"),
        ("FIN_PLUGIN_ROOT_MODEL_41", "/x"),
        ("FIN_PLUGIN_ROOT_", "/x"),
        ("PATH", "/usr/bin"),
    ]);
    assert_eq!(roots.handles().collect::<Vec<_>>(), ["model:m", "pkg"]);
    // Every vector's variable names its handle.
    let text = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../fin-plugin-api/tests/fixtures/handle-vectors.json"),
    )
    .unwrap();
    let vectors: Value = serde_json::from_str(&text).unwrap();
    for v in vectors["handles"]["valid"].as_array().unwrap() {
        let roots = Roots::from_env([(v["env"].as_str().unwrap(), "/r")]);
        assert_eq!(
            roots.handles().collect::<Vec<_>>(),
            [v["handle"].as_str().unwrap()],
            "{v}"
        );
    }
    // The debug form names handles, never their roots.
    assert!(!format!("{roots:?}").contains("/p"));
}

#[test]
fn files_open_by_handle_and_refusals_follow_the_table() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let pkg = base.join("pkg");
    let tmp = base.join("tmp");
    std::fs::create_dir_all(pkg.join("sub")).unwrap();
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(pkg.join("a.txt"), "pkg-a").unwrap();
    std::fs::write(pkg.join("sub/b.txt"), "pkg-b").unwrap();
    let weights = base.join("weights.bin");
    std::fs::write(&weights, "w").unwrap();
    let roots = env(&[
        ("FIN_PLUGIN_ROOT_PKG", &pkg),
        ("FIN_PLUGIN_ROOT_TMP", &tmp),
        ("FIN_PLUGIN_ROOT_MODEL_6D", &weights),
        ("FIN_PLUGIN_ROOT_RUNTIME_72656C", Path::new("rel/x")),
        ("FIN_PLUGIN_ROOT_RUNTIME_676F6E65", &base.join("gone")),
        ("FIN_PLUGIN_ROOT_RUNTIME_6B696E64", &weights),
    ]);
    let dir_h = |access: &str| json!({ "kind": "dir", "access": access });
    let handles = json!({
        "pkg": dir_h("read"), "tmp": dir_h("readWrite"), "data": dir_h("readWrite"),
        "model:m": { "kind": "file", "access": "read" },
        "runtime:rel": dir_h("read"), "runtime:gone": dir_h("read"), "runtime:kind": dir_h("read"),
    });
    let op =
        |op: &str, handle: &str, path: &str| json!({ "op": op, "handle": handle, "path": path });
    let write = |handle: &str, path: &str, text: &str, mode: &str| json!({ "op": "write", "handle": handle, "path": path, "text": text, "mode": mode });
    let denied = |handle: &str| {
        err(
            "PLUGIN_PERMISSION_DENIED",
            json!({ "perm": "fs", "handle": handle }),
        )
    };
    let read_only = |handle: &str| {
        err(
            "PLUGIN_PERMISSION_DENIED",
            json!({ "perm": "fs", "handle": handle, "access": "readWrite" }),
        )
    };
    let protocol = |reason: &str, handle: &str| {
        err(
            "PLUGIN_PROTOCOL",
            json!({ "reason": reason, "handle": handle }),
        )
    };
    let bad_path = |why: &str, handle: &str| {
        err(
            "PLUGIN_PROTOCOL",
            json!({ "reason": "path", "why": why, "handle": handle }),
        )
    };
    let io = |handle: &str, path: &str| {
        err(
            "PLUGIN_COMMAND_FAILED",
            json!({ "reason": "io", "handle": handle, "path": path }),
        )
    };
    let cases = [
        (op("read", "pkg", "a.txt"), ok(json!("pkg-a"))),
        (op("read", "pkg", "sub/b.txt"), ok(json!("pkg-b"))),
        (op("list", "pkg", ""), ok(json!(["a.txt:file", "sub:dir"]))),
        (op("list", "pkg", "sub"), ok(json!(["b.txt:file"]))),
        // Not the job's handle, or not a handle at all.
        (op("read", "out", "a"), denied("out")),
        (op("read", "bogus", "a"), denied("bogus")),
        // A write under a read-only handle.
        (write("pkg", "x", "x", "write"), read_only("pkg")),
        (write("pkg", "x", "x", "readWrite"), read_only("pkg")),
        (op("remove", "pkg", "a.txt"), read_only("pkg")),
        // Listed, but the process has no root for it; a root that is relative, missing or of
        // the wrong kind.
        (op("read", "data", "a"), protocol("handleUnknown", "data")),
        (
            op("list", "runtime:rel", ""),
            protocol("handleRoot", "runtime:rel"),
        ),
        (
            op("list", "runtime:gone", ""),
            protocol("handleRoot", "runtime:gone"),
        ),
        (
            op("list", "runtime:kind", ""),
            protocol("handleRoot", "runtime:kind"),
        ),
        // The relative-path rule.
        (op("read", "pkg", "../a.txt"), bad_path("dot", "pkg")),
        (op("read", "pkg", "sub/../a.txt"), bad_path("dot", "pkg")),
        (op("read", "pkg", "./a.txt"), bad_path("dot", "pkg")),
        (op("read", "pkg", "/etc/passwd"), bad_path("empty", "pkg")),
        (op("read", "pkg", "sub//b.txt"), bad_path("empty", "pkg")),
        (
            op("read", "pkg", "sub\\b.txt"),
            bad_path("backslash", "pkg"),
        ),
        (op("read", "pkg", "C:a.txt"), bad_path("colon", "pkg")),
        (op("read", "pkg", "a\u{0}b"), bad_path("control", "pkg")),
        (
            op("read", "pkg", &"a".repeat(1025)),
            bad_path("long", "pkg"),
        ),
        // `""` is a directory handle's root only for `list`, a file handle's only for `open`.
        (op("read", "pkg", ""), bad_path("empty", "pkg")),
        (op("read", "model:m", ""), ok(json!("w"))),
        (
            op("read", "model:m", "a"),
            bad_path("fileHandle", "model:m"),
        ),
        (op("list", "model:m", ""), bad_path("fileHandle", "model:m")),
        // I/O: named by handle and relative path, never the root.
        (op("read", "pkg", "missing.txt"), io("pkg", "missing.txt")),
        (op("list", "pkg", "missing"), io("pkg", "missing")),
        (
            op("read", "pkg", "sub"),
            err(
                "PLUGIN_COMMAND_FAILED",
                json!({ "reason": "notRegular", "handle": "pkg", "path": "sub" }),
            ),
        ),
        // Writes: `write` creates (parents made) and truncates, `readWrite` keeps the rest.
        (write("tmp", "deep/new.txt", "hello", "write"), ok(json!(5))),
        (write("tmp", "deep/new.txt", "hi", "write"), ok(json!(2))),
        (op("read", "tmp", "deep/new.txt"), ok(json!("hi"))),
        (
            json!({ "op": "write", "handle": "tmp", "path": "deep/new.txt", "text": "!", "mode": "readWrite", "at": 2 }),
            ok(json!(3)),
        ),
        (op("read", "tmp", "deep/new.txt"), ok(json!("hi!"))),
        (write("tmp", "rw.txt", "r", "readWrite"), ok(json!(1))),
        (
            op("list", "tmp", ""),
            ok(json!(["deep:dir", "rw.txt:file"])),
        ),
        // A directory opened for writing is not a regular file, as a read (#513).
        (
            write("tmp", "deep", "x", "write"),
            err(
                "PLUGIN_COMMAND_FAILED",
                json!({ "reason": "notRegular", "handle": "tmp", "path": "deep" }),
            ),
        ),
        (
            write("tmp", "deep", "x", "readWrite"),
            err(
                "PLUGIN_COMMAND_FAILED",
                json!({ "reason": "notRegular", "handle": "tmp", "path": "deep" }),
            ),
        ),
        // An open file is held to its mode.
        (
            op("readBack", "tmp", "rw.txt"),
            err(
                "PLUGIN_PERMISSION_DENIED",
                json!({ "perm": "fs", "handle": "tmp", "access": "read" }),
            ),
        ),
        (
            op("writeReadOnly", "tmp", "rw.txt"),
            err(
                "PLUGIN_PERMISSION_DENIED",
                json!({ "perm": "fs", "handle": "tmp", "access": "readWrite" }),
            ),
        ),
        // `remove` takes a file or a directory with all it holds, never the root.
        (op("remove", "tmp", "deep"), ok(Value::Null)),
        (op("list", "tmp", ""), ok(json!(["rw.txt:file"]))),
        (op("remove", "tmp", ""), bad_path("empty", "tmp")),
        (op("remove", "tmp", "nope"), io("tmp", "nope")),
    ];
    let ops: Vec<Value> = cases.iter().map(|(o, _)| o.clone()).collect();
    let got = script(roots, handles, json!([]), json!(ops));
    for ((op, want), got) in cases.iter().zip(&got) {
        assert_eq!(got, want, "{op}");
    }
    assert_eq!(got.len(), cases.len());
    let root = base.to_string_lossy().into_owned();
    assert!(
        !Value::Array(got).to_string().contains(&root),
        "no answer names a root"
    );
}

#[cfg(unix)]
#[test]
fn links_are_refused_under_in_and_out_only() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let (pkg, input) = (base.join("pkg"), base.join("in"));
    std::fs::create_dir_all(&pkg).unwrap();
    std::fs::create_dir_all(input.join("d")).unwrap();
    std::fs::write(pkg.join("a.txt"), "pkg-a").unwrap();
    std::fs::write(input.join("x.txt"), "x").unwrap();
    std::os::unix::fs::symlink(pkg.join("a.txt"), pkg.join("l.txt")).unwrap();
    std::os::unix::fs::symlink(pkg.join("a.txt"), input.join("l.txt")).unwrap();
    std::os::unix::fs::symlink(&pkg, input.join("ld")).unwrap();
    let roots = env(&[
        ("FIN_PLUGIN_ROOT_PKG", &pkg),
        ("FIN_PLUGIN_ROOT_IN", &input),
    ]);
    let handles = json!({ "pkg": { "kind": "dir", "access": "read" }, "in": { "kind": "dir", "access": "read" } });
    let op =
        |op: &str, handle: &str, path: &str| json!({ "op": op, "handle": handle, "path": path });
    let link = |path: &str| {
        err(
            "PLUGIN_PROTOCOL",
            json!({ "reason": "link", "handle": "in", "path": path }),
        )
    };
    let got = script(
        roots,
        handles,
        json!([]),
        json!([
            op("read", "pkg", "l.txt"),
            op("read", "in", "x.txt"),
            op("read", "in", "l.txt"),
            op("list", "in", "ld"),
            op("list", "in", ""),
            op("read", "in", "d"),
        ]),
    );
    assert_eq!(
        got,
        [
            ok(json!("pkg-a")),
            ok(json!("x")),
            link("l.txt"),
            link("ld"),
            ok(json!(["d:dir", "l.txt:link", "ld:link", "x.txt:file"])),
            err(
                "PLUGIN_PROTOCOL",
                json!({ "reason": "notRegular", "handle": "in", "path": "d" }),
            ),
        ]
    );
}

/// #447: under `in` and `out` a link at any segment under the root is refused, by `open`
/// (read, write with its parents made, readWrite), `list` and `remove`, and nothing is read,
/// made or removed through it; the root itself may be a link. Under `tmp` links are followed.
#[cfg(unix)]
#[test]
fn a_link_at_any_segment_under_in_and_out_is_refused() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let (input, output, tmp) = (base.join("in"), base.join("out"), base.join("tmp"));
    let (away_in, away_out) = (base.join("away-in"), base.join("away-out"));
    for d in [&input, &output, &tmp, &away_in.join("sub"), &away_out] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::create_dir_all(output.join("tree/real")).unwrap();
    std::fs::write(away_in.join("x.txt"), "away").unwrap();
    std::fs::write(away_out.join("x.txt"), "away").unwrap();
    std::fs::write(output.join("tree/real/f.txt"), "f").unwrap();
    symlink(&away_in, input.join("via")).unwrap();
    symlink(&away_out, output.join("via")).unwrap();
    symlink(&away_in, tmp.join("via")).unwrap();
    // A link inside a removed tree: unlinked, what it points to kept.
    symlink(&away_out, output.join("tree/l")).unwrap();
    // The root itself may be a link (the host's).
    symlink(&input, base.join("in-root")).unwrap();
    let roots = env(&[
        ("FIN_PLUGIN_ROOT_IN", &base.join("in-root")),
        ("FIN_PLUGIN_ROOT_OUT", &output),
        ("FIN_PLUGIN_ROOT_TMP", &tmp),
    ]);
    let rw = json!({ "kind": "dir", "access": "readWrite" });
    let handles = json!({ "in": { "kind": "dir", "access": "read" }, "out": rw, "tmp": rw });
    let op =
        |op: &str, handle: &str, path: &str| json!({ "op": op, "handle": handle, "path": path });
    let write = |path: &str, mode: &str| json!({ "op": "write", "handle": "out", "path": path, "text": "x", "mode": mode });
    let link = |handle: &str, path: &str| {
        err(
            "PLUGIN_PROTOCOL",
            json!({ "reason": "link", "handle": handle, "path": path }),
        )
    };
    let not_regular = |handle: &str, path: &str| {
        err(
            "PLUGIN_PROTOCOL",
            json!({ "reason": "notRegular", "handle": handle, "path": path }),
        )
    };
    let cases = [
        (op("read", "in", "via/x.txt"), link("in", "via/x.txt")),
        (op("list", "in", "via/sub"), link("in", "via/sub")),
        (op("list", "in", "via"), link("in", "via")),
        (write("via/new.txt", "write"), link("out", "via/new.txt")),
        (
            write("via/deep/new.txt", "write"),
            link("out", "via/deep/new.txt"),
        ),
        (write("via/x.txt", "readWrite"), link("out", "via/x.txt")),
        (op("remove", "out", "via/x.txt"), link("out", "via/x.txt")),
        // Under `tmp` the link is followed.
        (op("read", "tmp", "via/x.txt"), ok(json!("away"))),
        // A real path still opens, its parents made; `""` lists the (linked) root.
        (write("made/new.txt", "write"), ok(json!(1))),
        // Under `out` a directory opened for writing is the host's fault (#513).
        (write("made", "write"), not_regular("out", "made")),
        (write("made", "readWrite"), not_regular("out", "made")),
        (op("list", "in", ""), ok(json!(["via:link"]))),
        (op("remove", "out", "tree"), ok(Value::Null)),
        // The final link itself is removed, not what it points to.
        (op("remove", "out", "via"), ok(Value::Null)),
    ];
    let ops: Vec<Value> = cases.iter().map(|(o, _)| o.clone()).collect();
    let got = script(roots, handles, json!([]), json!(ops));
    for ((op, want), got) in cases.iter().zip(&got) {
        assert_eq!(got, want, "{op}");
    }
    assert_eq!(got.len(), cases.len());
    let mut away: Vec<_> = std::fs::read_dir(&away_out)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    away.sort();
    assert_eq!(away, ["x.txt"], "nothing made or removed through a link");
    assert_eq!(std::fs::read(away_out.join("x.txt")).unwrap(), b"away");
    assert_eq!(std::fs::read(output.join("made/new.txt")).unwrap(), b"x");
    assert!(!output.join("tree").exists() && !output.join("via").exists());
}

/// `remove` under `out` keeps each entry's own bytes through the descent: a name that is not
/// UTF-8 is removed as itself, never as its lossy spelling (`a\u{FFFD}`), which a sibling
/// may hold. Linux only (macOS file systems refuse such names).
#[cfg(target_os = "linux")]
#[test]
fn remove_keeps_raw_names() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let output = std::fs::canonicalize(dir.path()).unwrap().join("out");
    std::fs::create_dir_all(output.join("tree/sub")).unwrap();
    let raw = std::ffi::OsStr::from_bytes(b"a\xff");
    std::fs::write(output.join("tree").join(raw), "raw").unwrap();
    std::fs::write(output.join("tree/sub").join(raw), "raw").unwrap();
    std::fs::write(output.join("tree/a\u{FFFD}"), "lossy").unwrap();
    std::fs::write(output.join("a\u{FFFD}"), "kept").unwrap();
    let roots = env(&[("FIN_PLUGIN_ROOT_OUT", &output)]);
    let handles = json!({ "out": { "kind": "dir", "access": "readWrite" } });
    let got = script(
        roots,
        handles,
        json!([]),
        json!([{ "op": "remove", "handle": "out", "path": "tree" }]),
    );
    assert_eq!(got, [ok(Value::Null)]);
    assert!(!output.join("tree").exists());
    assert_eq!(std::fs::read(output.join("a\u{FFFD}")).unwrap(), b"kept");
}

/// The descent needs only search permission on a directory above the file (`O_PATH` on
/// Linux, `O_SEARCH` on macOS), as a plain open does. Other Unixes open walked directories
/// for reading (a recorded residual), so the case runs only where the walk takes search alone.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_search_only_parent_is_walked() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let input = std::fs::canonicalize(dir.path()).unwrap().join("in");
    std::fs::create_dir_all(input.join("x/y")).unwrap();
    std::fs::write(input.join("x/y/f.txt"), "f").unwrap();
    let mode = |m: u32| {
        std::fs::set_permissions(input.join("x"), std::fs::Permissions::from_mode(m)).unwrap()
    };
    mode(0o311);
    let roots = env(&[("FIN_PLUGIN_ROOT_IN", &input)]);
    let handles = json!({ "in": { "kind": "dir", "access": "read" } });
    let got = script(
        roots,
        handles,
        json!([]),
        json!([
            { "op": "read", "handle": "in", "path": "x/y/f.txt" },
            { "op": "list", "handle": "in", "path": "x/y" },
        ]),
    );
    mode(0o755);
    assert_eq!(got, [ok(json!("f")), ok(json!(["f.txt:file"]))]);
}

/// Windows: a final file symlink, directory symlink or junction under `in` is `link`, never
/// an I/O error from opening a directory's reparse point. Runs on the Windows host; a host
/// that may not make symlinks (no developer mode) checks the junction only.
#[cfg(windows)]
#[test]
fn final_reparse_points_are_links_on_windows() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let (input, away) = (base.join("in"), base.join("away"));
    std::fs::create_dir_all(&input).unwrap();
    std::fs::create_dir_all(away.join("d")).unwrap();
    std::fs::write(away.join("f.txt"), "away").unwrap();
    let junction = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(input.join("junction"))
        .arg(away.join("d"))
        .status()
        .unwrap();
    assert!(junction.success(), "mklink /J");
    let mut names = vec!["junction"];
    if std::os::windows::fs::symlink_file(away.join("f.txt"), input.join("file-link")).is_ok() {
        names.push("file-link");
    }
    if std::os::windows::fs::symlink_dir(away.join("d"), input.join("dir-link")).is_ok() {
        names.push("dir-link");
    }
    let roots = env(&[("FIN_PLUGIN_ROOT_IN", &input)]);
    let handles = json!({ "in": { "kind": "dir", "access": "read" } });
    let ops: Vec<Value> = names
        .iter()
        .flat_map(|n| {
            [
                json!({ "op": "read", "handle": "in", "path": n }),
                json!({ "op": "list", "handle": "in", "path": n }),
            ]
        })
        .collect();
    let got = script(roots, handles, json!([]), json!(ops));
    let want: Vec<Value> = names
        .iter()
        .flat_map(|n| {
            let link = err(
                "PLUGIN_PROTOCOL",
                json!({ "reason": "link", "handle": "in", "path": n }),
            );
            [link.clone(), link]
        })
        .collect();
    assert_eq!(got, want);
    assert_eq!(std::fs::read(away.join("f.txt")).unwrap(), b"away");
}

/// A FIFO under a handle is refused at once, never opened blocking (no writer, no reader):
/// `notRegular`, the handle's code. Guarded by a timeout so a hang fails the test.
#[cfg(unix)]
#[test]
fn fifos_are_refused_without_blocking() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let (pkg, input, tmp) = (base.join("pkg"), base.join("in"), base.join("tmp"));
    for (d, name) in [(&pkg, "f"), (&input, "f"), (&tmp, "f")] {
        std::fs::create_dir_all(d).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(d.join(name))
            .status()
            .unwrap();
        assert!(made.success());
    }
    let roots = env(&[
        ("FIN_PLUGIN_ROOT_PKG", &pkg),
        ("FIN_PLUGIN_ROOT_IN", &input),
        ("FIN_PLUGIN_ROOT_TMP", &tmp),
    ]);
    let handles = json!({
        "pkg": { "kind": "dir", "access": "read" },
        "in": { "kind": "dir", "access": "read" },
        "tmp": { "kind": "dir", "access": "readWrite" },
    });
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let got = script(
            roots,
            handles,
            json!([]),
            json!([
                { "op": "read", "handle": "pkg", "path": "f" },
                { "op": "read", "handle": "in", "path": "f" },
                { "op": "write", "handle": "tmp", "path": "f", "mode": "write", "text": "x" },
                { "op": "write", "handle": "tmp", "path": "f", "mode": "readWrite", "text": "x" },
            ]),
        );
        let _ = tx.send(got);
    });
    let got = rx
        .recv_timeout(std::time::Duration::from_secs(20))
        .expect("opening a FIFO blocked");
    let not_regular = |code: &str, handle: &str| {
        err(
            code,
            json!({ "reason": "notRegular", "handle": handle, "path": "f" }),
        )
    };
    assert_eq!(
        got,
        [
            not_regular("PLUGIN_COMMAND_FAILED", "pkg"),
            not_regular("PLUGIN_PROTOCOL", "in"),
            not_regular("PLUGIN_COMMAND_FAILED", "tmp"),
            not_regular("PLUGIN_COMMAND_FAILED", "tmp"),
        ]
    );
}

#[test]
fn job_files_open_by_handle_under_fin_shm_rules() {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let (input, output) = (base.join("in"), base.join("out"));
    std::fs::create_dir_all(input.join("d")).unwrap();
    std::fs::create_dir_all(output.join("sub")).unwrap();
    for name in ["pcm.bin", "sized.bin", "w.bin"] {
        std::fs::write(input.join(name), "abcdef").unwrap();
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(input.join("pcm.bin"), input.join("link.bin")).unwrap();
        std::os::unix::fs::symlink(output.join("sub"), output.join("o-link")).unwrap();
    }
    let roots = env(&[
        ("FIN_PLUGIN_ROOT_IN", &input),
        ("FIN_PLUGIN_ROOT_OUT", &output),
    ]);
    let handles = json!({ "in": { "kind": "dir", "access": "read" }, "out": { "kind": "dir", "access": "readWrite" } });
    let file = |handle: &str, path: &str, mode: &str, bytes: Option<u64>| {
        let mut f = json!({ "name": format!("{handle}/{path}"), "handle": handle, "path": path, "mode": mode });
        if let Some(b) = bytes {
            f["bytes"] = json!(b);
        }
        f
    };
    let files = json!([
        file("in", "pcm.bin", "read", None),
        file("in", "sized.bin", "read", Some(8)),
        file("in", "d", "read", None),
        file("in", "w.bin", "write", None),
        file("in", "link.bin", "read", None),
        file("out", "a.json", "write", None),
        file("out", "sized.bin", "write", Some(8)),
        file("out", "ro.bin", "read", None),
        file("out", "o-link/o.bin", "write", None),
        file("out", "sub", "write", None),
    ]);
    let input_op = |name: &str, cap: u64| json!({ "op": "input", "name": name, "cap": cap });
    let output_op = |name: &str, declared: u64, chunks: &[&str]| json!({ "op": "output", "name": name, "declared": declared, "chunks": chunks });
    let shm =
        |code: &str, reason: &str, file: &str| err(code, json!({ "reason": reason, "file": file }));
    let mode = |access: &str, file: &str| {
        err(
            "PLUGIN_PERMISSION_DENIED",
            json!({ "perm": "fs", "access": access, "file": file }),
        )
    };
    #[cfg_attr(not(unix), allow(unused_mut))] // Unix adds the link cases below.
    let mut cases = vec![
        (input_op("in/pcm.bin", 64), ok(json!("abcdef"))),
        // An input that is not what the host granted is the host's fault: `PLUGIN_PROTOCOL
        // {reason, file}`, the file by its name, never its path.
        (
            input_op("in/pcm.bin", 3),
            shm("PLUGIN_PROTOCOL", "size", "in/pcm.bin"),
        ),
        (
            input_op("in/sized.bin", 64),
            shm("PLUGIN_PROTOCOL", "size", "in/sized.bin"),
        ),
        (
            input_op("in/d", 64),
            shm("PLUGIN_PROTOCOL", "notRegular", "in/d"),
        ),
        (input_op("in/w.bin", 64), mode("read", "in/w.bin")),
        (
            input_op("in/nope", 64),
            shm("PLUGIN_PROTOCOL", "noFile", "in/nope"),
        ),
        // Outputs take exactly their declared size.
        (output_op("out/a.json", 4, &["ab", "cd"]), ok(Value::Null)),
        (
            output_op("out/a.json", 4, &["ab", "cd", "e"]),
            shm("PLUGIN_OUTPUT_INVALID", "size", "out/a.json"),
        ),
        (
            output_op("out/a.json", 4, &["ab"]),
            shm("PLUGIN_OUTPUT_INVALID", "truncated", "out/a.json"),
        ),
        (
            output_op("out/sized.bin", 4, &["abcd"]),
            shm("PLUGIN_OUTPUT_INVALID", "size", "out/sized.bin"),
        ),
        // An output that is a directory is not a regular file (#693), never an I/O failure.
        (
            output_op("out/sub", 1, &["x"]),
            shm("PLUGIN_OUTPUT_INVALID", "notRegular", "out/sub"),
        ),
        (
            output_op("out/ro.bin", 4, &["abcd"]),
            mode("write", "out/ro.bin"),
        ),
        // An output under a read-only handle.
        (
            output_op("in/pcm.bin", 1, &["x"]),
            err(
                "PLUGIN_PERMISSION_DENIED",
                json!({ "perm": "fs", "handle": "in", "access": "readWrite" }),
            ),
        ),
        (json!({ "op": "files" }), ok(files.clone())),
    ];
    #[cfg(unix)]
    cases.extend([
        // A link is never followed, at the file or any segment above it.
        (
            input_op("in/link.bin", 64),
            shm("PLUGIN_PROTOCOL", "link", "in/link.bin"),
        ),
        (
            output_op("out/o-link/o.bin", 1, &["x"]),
            shm("PLUGIN_OUTPUT_INVALID", "link", "out/o-link/o.bin"),
        ),
    ]);
    let ops: Vec<Value> = cases.iter().map(|(o, _)| o.clone()).collect();
    let got = script(roots, handles, files, json!(ops));
    for ((op, want), got) in cases.iter().zip(&got) {
        assert_eq!(got, want, "{op}");
    }
    assert_eq!(got.len(), cases.len());
    // The last good write of `out/a.json` was the truncated one's fresh file.
    assert_eq!(std::fs::read(output.join("a.json")).unwrap(), b"ab");
    let root = base.to_string_lossy().into_owned();
    assert!(!Value::Array(got).to_string().contains(&root));
}
