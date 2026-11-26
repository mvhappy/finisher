//! What the SDK's ONNX rows share (`tests/onnx.rs`, `tests/onnx_version.rs`).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::Once;

use fin_plugin_api::protocol::handles::{Handle, root_env_name};
use fin_plugin_api::protocol::{PluginContext, PluginError};
use fin_plugin_sdk::onnx;
use fin_plugin_sdk::roots::Roots;
use serde_json::json;

pub const PIN: &str = include_str!("../../../../third_party/onnxruntime.json");

pub fn telemetry_off() {
    static ONCE: Once = Once::new();
    // SAFETY: set once, before any test of this binary reads the environment.
    ONCE.call_once(|| unsafe { std::env::set_var("ORT_DISABLE_TELEMETRY", "1") });
}

pub fn pin() -> serde_json::Value {
    serde_json::from_str(PIN).unwrap()
}

pub fn platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", _) => "darwin-arm64",
        ("windows", _) => "win32-x64",
        (_, "aarch64") => "linux-arm64",
        _ => "linux-x64",
    }
}

pub fn require() -> bool {
    std::env::var_os("FIN_REQUIRE_MODELS").is_some_and(|v| v == "1")
}

/// The pinned library's folder, or `None` (skipped with a notice) when it is not on this host.
pub fn ort_dir() -> Option<PathBuf> {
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

pub fn roots(pairs: &[(&str, &Path)]) -> Roots {
    Roots::from_env(pairs.iter().map(|(h, p)| {
        let handle: Handle = h.parse().unwrap();
        (root_env_name(&handle), p.as_os_str().to_owned())
    }))
}

pub fn context(version: Option<&str>, handles: &[&str]) -> PluginContext {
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

pub fn reason(e: &PluginError) -> (&str, Option<&str>) {
    (
        e.code.as_str(),
        e.details.get("reason").and_then(|v| v.as_str()),
    )
}

pub fn runtime_failure(e: &PluginError, want: &str) {
    assert_eq!(reason(e), ("ANALYSIS_FAILED", Some(want)), "{e:?}");
    assert_eq!(e.details["stage"], "runtime");
}
