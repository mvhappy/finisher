//! ONNX Runtime's telemetry is off in every plugin process that may load it (#157, owner ruling
//! 2026-11-25): the SDK's switches ([`fin_plugin_sdk::onnx_telemetry`]) and a tripwire that holds
//! every ONNX Runtime environment built in this workspace to them (8C plan Task 11).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use fin_plugin_sdk::onnx_telemetry::{self, TelemetryNotDisabled};

#[test]
fn switches_are_the_ones_onnx_runtime_reads() {
    // The variable the 1DS builds read before initialising (1 or 0 only), and the value
    // `ort::EnvironmentBuilder::with_telemetry` takes (`false` calls `DisableTelemetryEvents`).
    assert_eq!(onnx_telemetry::DISABLE_ENV, "ORT_DISABLE_TELEMETRY");
    assert_eq!(onnx_telemetry::DISABLE_VALUE, "1");
    const { assert!(!onnx_telemetry::TELEMETRY_EVENTS) };
}

#[test]
fn only_exactly_one_disables() {
    assert!(onnx_telemetry::disabled_by(Some(OsStr::new("1"))));
    for v in ["0", "", "true", "yes", " 1", "1 ", "01"] {
        assert!(!onnx_telemetry::disabled_by(Some(OsStr::new(v))), "{v:?}");
    }
    assert!(!onnx_telemetry::disabled_by(None));
}

#[test]
fn check_names_what_it_found() {
    assert_eq!(onnx_telemetry::check_value(Some(OsStr::new("1"))), Ok(()));
    let unset = onnx_telemetry::check_value(None).unwrap_err();
    assert_eq!(unset, TelemetryNotDisabled { found: None });
    assert!(
        unset.to_string().contains("ORT_DISABLE_TELEMETRY"),
        "{unset}"
    );
    let zero = onnx_telemetry::check_value(Some(OsStr::new("0"))).unwrap_err();
    assert_eq!(zero.found.as_deref(), Some("0"));
}

/// Where an ONNX Runtime environment is made through `ort`: its builders (`ort::init`,
/// `ort::init_from`, `EnvironmentBuilder`).
fn builds_ort_environment(text: &str) -> bool {
    ["ort::init(", "ort::init_from(", "EnvironmentBuilder"]
        .iter()
        .any(|m| text.contains(m))
}

/// A file that builds an environment must take both switches from the SDK.
fn uses_the_switches(text: &str) -> bool {
    text.contains("onnx_telemetry::check")
        && text.contains("with_telemetry(")
        && text.contains("onnx_telemetry::TELEMETRY_EVENTS")
}

/// A file's code without its comment lines (docs may name the builders).
fn code_of(text: &str) -> String {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether a `Cargo.toml` depends on `ort` (in any dependency table).
fn depends_on_ort(manifest: &str) -> bool {
    manifest.lines().map(str::trim_start).any(|l| {
        l.strip_prefix("ort")
            .is_some_and(|rest| rest.starts_with([' ', '=', '.']))
    })
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn the_tripwire_bites() {
    // A builder without the switches is caught; with them it passes; a crate naming `ort` is seen.
    let bare = "let env = ort::init_from(lib)?.build()?;";
    assert!(builds_ort_environment(bare) && !uses_the_switches(bare));
    let good = "onnx_telemetry::check()?; ort::init_from(lib)?.with_telemetry(onnx_telemetry::TELEMETRY_EVENTS).build()?;";
    assert!(builds_ort_environment(good) && uses_the_switches(good));
    assert!(depends_on_ort(
        "[dependencies]\nort = { workspace = true }\n"
    ));
    assert!(depends_on_ort("ort.workspace = true"));
    assert!(!depends_on_ort("ort-sys = \"2\"\nsort = 1\n"));
    assert!(!builds_ort_environment(&code_of(
        "//! `ort::init_from(lib)` in a doc\nfn f() {}"
    )));
}

#[test]
fn every_ort_environment_in_the_workspace_turns_telemetry_off() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut offenders = Vec::new();
    for c in std::fs::read_dir(&crates).unwrap().flatten() {
        let dir = c.path();
        let Ok(manifest) = std::fs::read_to_string(dir.join("Cargo.toml")) else {
            continue;
        };
        let mut files = Vec::new();
        rust_files(&dir.join("src"), &mut files);
        let mut builders = 0;
        for f in files {
            let text = code_of(&std::fs::read_to_string(&f).unwrap());
            if builds_ort_environment(&text) {
                builders += 1;
                if !uses_the_switches(&text) {
                    offenders.push(f.display().to_string());
                }
            }
        }
        // A crate linking `ort` builds its environment itself, with the switches (8C Task 11).
        if depends_on_ort(&manifest) && builders == 0 {
            offenders.push(format!(
                "{} (depends on ort, builds no environment)",
                dir.display()
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "an ONNX Runtime environment must call onnx_telemetry::check() before loading the library \
         and pass onnx_telemetry::TELEMETRY_EVENTS to with_telemetry: {offenders:?}"
    );
}
