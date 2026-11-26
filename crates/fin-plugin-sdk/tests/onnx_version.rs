//! `onnx_refuses_version_mismatch` (plan 8C Task 11), in a process of its own: a process maps one
//! ONNX Runtime library, so the rows run in order in one test.
#![cfg(feature = "onnx")]

mod onnx_common;

use fin_plugin_sdk::onnx::{self, Onnx};
use onnx_common::*;

#[test]
fn onnx_refuses_version_mismatch() {
    telemetry_off();
    let ctx = |v: &str| context(Some(v), &[onnx::RUNTIME_HANDLE]);
    // A fake library (not a shared object) under the right name: refused when it is mapped.
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join(onnx::file_name("1.31.0")), b"not a library").unwrap();
    let r = roots(&[(onnx::RUNTIME_HANDLE, tmp.path())]);
    runtime_failure(&Onnx::init_with(&r, &ctx("1.31.0")).unwrap_err(), "load");
    let Some(dir) = ort_dir() else { return };
    let version = pin()["version"].as_str().unwrap().to_owned();
    // The real library under another version's name: it reports its own version, refused, and
    // no environment is built.
    let other = tempfile::tempdir().unwrap();
    std::fs::copy(
        dir.join(onnx::file_name(&version)),
        other.path().join(onnx::file_name("1.30.0")),
    )
    .unwrap();
    let r_other = roots(&[(onnx::RUNTIME_HANDLE, other.path())]);
    let e = Onnx::init_with(&r_other, &ctx("1.30.0")).unwrap_err();
    runtime_failure(&e, "version");
    assert!(e.message.contains(&version), "{}", e.message);
    assert!(
        !e.message.contains(&*other.path().to_string_lossy()),
        "{}",
        e.message
    );
    // The pinned library loads.
    let r = roots(&[(onnx::RUNTIME_HANDLE, &dir)]);
    assert_eq!(
        Onnx::init_with(&r, &ctx(&version)).unwrap().version(),
        version
    );
    // Once one runs, another library is refused without being mapped.
    let e = Onnx::init_with(&r_other, &ctx("1.30.0")).unwrap_err();
    runtime_failure(&e, "loaded");
}
