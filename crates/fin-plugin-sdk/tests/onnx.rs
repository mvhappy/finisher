//! The SDK's `onnx` feature (plan 8C Task 11): the host's ONNX Runtime loaded by absolute path
//! under `runtime:onnxruntime`, refused at another version, and sessions whose external data
//! must come from the model's own file list.
//!
//! Rows that need the real library find it at `$FIN_ONNXRUNTIME_DIR`, else where
//! `scripts/fetch-onnxruntime.mjs` places it (`resources/native/onnxruntime/<platform>/`); they
//! skip with a notice when it is absent, and fail instead under `FIN_REQUIRE_MODELS=1`.
#![cfg(feature = "onnx")]

use std::path::{Path, PathBuf};
use std::sync::Once;

use fin_plugin_api::protocol::handles::{Handle, root_env_name};
use fin_plugin_api::protocol::{ModelPath, PluginContext, PluginError};
use fin_plugin_sdk::onnx::{self, Onnx, ort};
use fin_plugin_sdk::roots::Roots;
use serde_json::json;

const PIN: &str = include_str!("../../../third_party/onnxruntime.json");

fn telemetry_off() {
    static ONCE: Once = Once::new();
    // SAFETY: set once, before any test of this binary reads the environment.
    ONCE.call_once(|| unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") });
}

fn pin() -> serde_json::Value {
    serde_json::from_str(PIN).unwrap()
}

fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => "darwin-arm64",
        ("windows", _) => "win32-x64",
        (_, "aarch64") => "linux-arm64",
        _ => "linux-x64",
    }
}

fn require() -> bool {
    std::env::var_os("FIN_REQUIRE_MODELS").is_some_and(|v| v == "1")
}

/// The pinned library's folder, or `None` (skipped with a notice) when it is not on this host.
fn ort_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("FIN_ONNXRUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../resources/native/onnxruntime")
                .join(platform())
        });
    let version = pin()["version"].as_str().unwrap().to_owned();
    if dir.join(onnx::file_name(&version)).is_file() {
        return Some(dir);
    }
    assert!(
        !require(),
        "FIN_REQUIRE_MODELS=1 and no ONNX Runtime library in {dir:?}"
    );
    eprintln!(
        "skipped: no ONNX Runtime library (set FIN_ONNXRUNTIME_DIR or run fetch-onnxruntime)"
    );
    None
}

fn roots(pairs: &[(&str, &Path)]) -> Roots {
    Roots::from_env(pairs.iter().map(|(h, p)| {
        let handle: Handle = h.parse().unwrap();
        (root_env_name(&handle), p.as_os_str().to_owned())
    }))
}

fn context(version: Option<&str>, handles: &[&str]) -> PluginContext {
    let handles: serde_json::Map<_, _> = handles
        .iter()
        .map(|h| (h.to_string(), json!({"kind": "dir", "access": "read"})))
        .collect();
    let mut ctx = json!({
        "hostApi": "1.2.0",
        "plugin": {"id": "@finisher/speech", "version": "1.0.0"},
        "grants": [],
        "handles": handles,
        "locale": "en",
        "limits": {"timeoutS": 60, "messageBytes": 1048576, "pageBytes": 768000},
    });
    if let Some(v) = version {
        ctx["runtimes"] = json!({"onnxruntime": {"version": v}});
    }
    serde_json::from_value(ctx).unwrap()
}

fn reason(e: &PluginError) -> (&str, Option<&str>) {
    (
        e.code.as_str(),
        e.details.get("reason").and_then(|v| v.as_str()),
    )
}

fn runtime_failure(e: &PluginError, want: &str) {
    assert_eq!(reason(e), ("ANALYSIS_FAILED", Some(want)), "{e:?}");
    assert_eq!(e.details["stage"], "runtime");
}

#[test]
fn file_names_are_the_pins() {
    // The names `fetch-onnxruntime.mjs` places: the basename of each platform's `lib`.
    let pin = pin();
    let version = pin["version"].as_str().unwrap();
    let lib = pin["platforms"][platform()]["lib"].as_str().unwrap();
    assert_eq!(lib.rsplit('/').next().unwrap(), onnx::file_name(version));
}

#[test]
fn onnx_refuses_version_mismatch() {
    telemetry_off();
    // A fake library (not a shared object) under the right name: refused when it is mapped.
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join(onnx::file_name("1.31.0")), b"not a library").unwrap();
    let r = roots(&[(onnx::RUNTIME_HANDLE, tmp.path())]);
    let e = Onnx::init_with(&r, &context(Some("1.31.0"), &[onnx::RUNTIME_HANDLE])).unwrap_err();
    runtime_failure(&e, "load");
    // The real library under another version's name: it reports its own version, refused.
    let Some(dir) = ort_dir() else { return };
    let version = pin()["version"].as_str().unwrap().to_owned();
    let other = tempfile::tempdir().unwrap();
    std::fs::copy(
        dir.join(onnx::file_name(&version)),
        other.path().join(onnx::file_name("1.30.0")),
    )
    .unwrap();
    let r = roots(&[(onnx::RUNTIME_HANDLE, other.path())]);
    let e = Onnx::init_with(&r, &context(Some("1.30.0"), &[onnx::RUNTIME_HANDLE])).unwrap_err();
    runtime_failure(&e, "version");
    assert!(e.message.contains("1.31.0") && !e.message.contains(&*other.path().to_string_lossy()));
}

#[test]
fn onnx_loads_by_absolute_path_only() {
    telemetry_off();
    // A relative root is the host's bug and refused before anything is mapped.
    let r = roots(&[(
        onnx::RUNTIME_HANDLE,
        Path::new("resources/native/onnxruntime"),
    )]);
    let e = Onnx::init_with(&r, &context(Some("1.31.0"), &[onnx::RUNTIME_HANDLE])).unwrap_err();
    assert_eq!(reason(&e), ("PLUGIN_PROTOCOL", Some("handleRoot")), "{e:?}");
    // A runtime the context does not name, or a handle it does not grant.
    let tmp = tempfile::tempdir().unwrap();
    let r = roots(&[(onnx::RUNTIME_HANDLE, tmp.path())]);
    let e = Onnx::init_with(&r, &context(None, &[onnx::RUNTIME_HANDLE])).unwrap_err();
    runtime_failure(&e, "path");
    let e = Onnx::init_with(&r, &context(Some("1.31.0"), &[])).unwrap_err();
    assert_eq!(e.code, "PLUGIN_PERMISSION_DENIED", "{e:?}");
}

// --- a tiny graph, written by hand: y = x + w, `w` stored externally ---

fn varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn len(n: u64, body: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    varint(n << 3 | 2, &mut o);
    varint(body.len() as u64, &mut o);
    o.extend_from_slice(body);
    o
}

fn int(n: u64, v: u64) -> Vec<u8> {
    let mut o = Vec::new();
    varint(n << 3, &mut o);
    varint(v, &mut o);
    o
}

fn value_info(name: &str) -> Vec<u8> {
    let shape = len(2, &len(1, &int(1, 1)));
    let tensor = len(1, &[int(1, 1), shape].concat());
    [len(1, name.as_bytes()), len(2, &tensor)].concat()
}

fn graph_with_external(location: &str) -> Vec<u8> {
    let entry = |k: &str, v: &str| len(13, &[len(1, k.as_bytes()), len(2, v.as_bytes())].concat());
    let w = [
        int(1, 1),
        int(2, 1),
        len(8, b"w"),
        entry("location", location),
        entry("offset", "0"),
        entry("length", "4"),
        int(14, 1),
    ]
    .concat();
    let node = [len(1, b"x"), len(1, b"w"), len(2, b"y"), len(4, b"Add")].concat();
    let graph = [
        len(1, &node),
        len(2, b"g"),
        len(5, &w),
        len(11, &value_info("x")),
        len(12, &value_info("y")),
    ]
    .concat();
    [int(1, 8), len(8, &int(2, 17)), len(7, &graph)].concat()
}

#[test]
fn onnx_external_data_from_model_dir_only() {
    telemetry_off();
    let Some(dir) = ort_dir() else { return };
    let version = pin()["version"].as_str().unwrap().to_owned();
    let ctx = context(Some(&version), &[onnx::RUNTIME_HANDLE, "model:tiny"]);
    let model_dir = tempfile::tempdir().unwrap();
    let r = roots(&[
        (onnx::RUNTIME_HANDLE, &dir),
        ("model:tiny", model_dir.path()),
    ]);
    let onnx = Onnx::init_with(&r, &ctx).unwrap();
    assert_eq!(onnx.version(), version);
    // The same library again is the same runtime.
    assert!(std::ptr::eq(onnx, Onnx::init_with(&r, &ctx).unwrap()));

    let m = model_dir.path();
    std::fs::write(m.join("w.bin"), 2.5f32.to_le_bytes()).unwrap();
    std::fs::write(m.join("x.bin"), 2.5f32.to_le_bytes()).unwrap();
    let abs = m.join("w.bin").to_string_lossy().into_owned();
    let cases = [
        ("ok.onnx", "w.bin", None),
        ("up.onnx", "../w.bin", Some("separator")),
        ("sub.onnx", "sub/w.bin", Some("separator")),
        ("back.onnx", "sub\\w.bin", Some("separator")),
        ("abs.onnx", abs.as_str(), Some("separator")),
        // In the folder, but not on the model's list.
        ("unlisted.onnx", "x.bin", Some("notListed")),
    ];
    let mut files = vec!["w.bin".to_string()];
    for (file, location, _) in &cases {
        std::fs::write(m.join(file), graph_with_external(location)).unwrap();
        files.push(file.to_string());
    }
    let model = ModelPath {
        id: "tiny".into(),
        sha256: "0".repeat(64),
        files,
    };
    for (file, _, refused) in cases {
        let got = onnx.session_with(&r, &ctx.handles, &model, file);
        match refused {
            None => {
                let mut s = got.unwrap();
                let x = ort::value::Tensor::from_array(([1usize], vec![1.0f32])).unwrap();
                let out = s.run(ort::inputs!["x" => x]).unwrap();
                let (_, y) = out["y"].try_extract_tensor::<f32>().unwrap();
                assert_eq!(y, [3.5]);
            }
            Some(rule) => {
                let e = got.unwrap_err();
                runtime_failure(&e, "externalData");
                let d = &e.details;
                assert_eq!(
                    (d["rule"].as_str(), d["model"].as_str()),
                    (Some(rule), Some("tiny"))
                );
                assert!(!e.message.contains(&*m.to_string_lossy()), "{}", e.message);
            }
        }
    }
    // A file the model does not list is refused before it is opened.
    let e = onnx
        .session_with(&r, &ctx.handles, &model, "x.bin")
        .unwrap_err();
    runtime_failure(&e, "path");
}
