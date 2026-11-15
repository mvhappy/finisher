//! An SVG's bytes, as the probe read them, staged for `media.svgCheck` (6D Decision 13, owner
//! decision 2026-11-15): `probe`, `probeBeneath` and `libraryProbeFile` take an optional `stage`
//! path, and when the file is an SVG the sanitiser's pre-pass accepted they write exactly those
//! bytes there (a private file made beside it, then renamed over it). `finisherd` copies it into
//! the check's `in/svg.svg`; fin-node itself never converts an SVG.
// The staging file is under the server's data, never a library path (`scripts/clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

use fin_core::CoreError;
use serde_json::json;

/// Writes `bytes` to `stage` (a path `finisherd` chose under its own data), replacing it.
pub fn write(stage: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let fail = |e: std::io::Error| {
        CoreError::new(
            "IO_ERROR",
            format!("the SVG could not be staged for its check: {e}"),
        )
        .with_details(json!({ "path": stage.to_string_lossy() }))
    };
    let name = stage
        .file_name()
        .ok_or_else(|| fail(std::io::Error::other("no file name")))?;
    let tmp = stage.with_file_name(format!(
        ".{}.{}-{}.tmp",
        name.to_string_lossy(),
        std::process::id(),
        crate::now_ms()
    ));
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let written = opts.open(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written.and_then(|()| std::fs::rename(&tmp, stage)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(fail(e));
    }
    Ok(())
}
