//! ONNX Runtime's telemetry, off in every plugin process that may load it (#157; owner ruling
//! 2026-11-25). Not behind the `onnx` feature, so the switches exist before 8C Task 11 links
//! `ort`; `tests/onnx_telemetry.rs` refuses any `ort` environment in the workspace built without
//! them.
//!
//! **What it is** (read 2026-11-25 in `Privacy.md` shipped in the official ONNX Runtime 1.31.1
//! packages, and in their binaries; the GitHub repository did not answer that day): official
//! builds send trace events to Microsoft, **on by default**, through one of two providers:
//! - **1DS** (`cpp_client_telemetry`, HTTPS to `mobile.events.data.microsoft.com/OneCollector`,
//!   plus a persistent device identifier under `Microsoft/DeveloperTools/.onnxruntime`): Linux and
//!   macOS official builds, and per `Privacy.md` "other Windows builds including our official
//!   releases". The Linux x64 and macOS arm64 1.31.1 libraries hold the endpoint, the
//!   identifier's path and the variable [`DISABLE_ENV`].
//! - **ETW TraceLogging** (provider `Microsoft.ML.ONNXRuntime`, class `WindowsTelemetry`): the
//!   win-x64 1.31.1 `onnxruntime.dll` on PyPI is this one; it holds no 1DS endpoint and no
//!   [`DISABLE_ENV`]. Events reach Microsoft only through the OS's diagnostic data, subject to the
//!   user's Windows consent. Which provider the pinned C archive `onnxruntime-win-x64-1.31.0.zip`
//!   carries is checked only on Windows (8C Task 27).
//!
//! **What turns it off** (`Privacy.md`, "Disabling Telemetry"):
//! - `ORT_DISABLE_TELEMETRY=1` **set before ONNX Runtime initialises**: on 1DS builds no uploader,
//!   no events and no device identifier for the process's lifetime. ORT parses it as a boolean,
//!   `0` or `1` only. The TraceLogging backend does not read it. finisherd sets it in every
//!   `plugin`-family process at spawn (`apps/finisherd/src/plugins/host/family.ts`
//!   `ORT_TELEMETRY_ENV`), since the environment is fixed then and a warm process serves many jobs.
//! - `OrtApi::DisableTelemetryEvents(env)`: the C API switch for both providers, which `ort`
//!   2.0.0-rc.15 calls from `EnvironmentBuilder::build` when given
//!   `with_telemetry(false)` (its default is `true`, which calls `EnableTelemetryEvents`). It runs
//!   after `CreateEnv`, so ORT may already have emitted a minimal initialisation event; that is
//!   why the variable is the primary switch on 1DS builds and this the only one on TraceLogging.
//!
//! **How Task 11 uses it:** `Onnx::init_from` calls [`check`] before it loads the library (a
//! refusal is `ANALYSIS_FAILED {stage: runtime}`), then builds the one environment as
//! `ort::init_from(lib)?.with_telemetry(onnx_telemetry::TELEMETRY_EVENTS)` before any session.

use std::ffi::OsStr;
use std::fmt;

/// The variable ONNX Runtime's 1DS builds read before they initialise.
pub const DISABLE_ENV: &str = "ORT_DISABLE_TELEMETRY";
/// Its value that turns telemetry off (ORT accepts `0` or `1`).
pub const DISABLE_VALUE: &str = "1";
/// What `ort::EnvironmentBuilder::with_telemetry` is given: `false`, so `build` calls
/// `DisableTelemetryEvents`.
pub const TELEMETRY_EVENTS: bool = false;

/// [`DISABLE_ENV`] was not exactly [`DISABLE_VALUE`] when ONNX Runtime was about to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TelemetryNotDisabled {
    /// The value found, if any (lossy UTF-8).
    pub found: Option<String>,
}

impl fmt::Display for TelemetryNotDisabled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.found {
            None => write!(f, "{DISABLE_ENV} is not set; ONNX Runtime is not loaded"),
            Some(v) => write!(
                f,
                "{DISABLE_ENV} is {v:?}, not {DISABLE_VALUE:?}; ONNX Runtime is not loaded"
            ),
        }
    }
}

impl std::error::Error for TelemetryNotDisabled {}

/// Whether `value` (of [`DISABLE_ENV`]) turns telemetry off: exactly [`DISABLE_VALUE`].
pub fn disabled_by(value: Option<&OsStr>) -> bool {
    value == Some(OsStr::new(DISABLE_VALUE))
}

/// [`check`] for a given value of [`DISABLE_ENV`].
pub fn check_value(value: Option<&OsStr>) -> Result<(), TelemetryNotDisabled> {
    if disabled_by(value) {
        Ok(())
    } else {
        Err(TelemetryNotDisabled {
            found: value.map(|v| v.to_string_lossy().into_owned()),
        })
    }
}

/// Refuses unless this process's [`DISABLE_ENV`] is [`DISABLE_VALUE`]: called before ONNX
/// Runtime is loaded, which is the last moment the variable still counts.
pub fn check() -> Result<(), TelemetryNotDisabled> {
    check_value(std::env::var_os(DISABLE_ENV).as_deref())
}
