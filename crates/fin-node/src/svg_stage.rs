//! An SVG's bytes, as the probe read them, staged for `media.svgCheck` (6D Decision 13, owner
//! decision 2026-11-15): `probe`, `probeBeneath` and `libraryProbeFile` take an optional `stage`
//! path, and when the file is an SVG (a sniff: fin-node parses no SVG) they copy its bytes there,
//! from the handle the fingerprint read, into a private file made beside it (`create_new`, no
//! link followed) and renamed over it. `finisherd` copies it into the check's `in/svg.svg`.
// The staging file is under the server's data, never a library path (`clippy-allow.json`).
#![allow(clippy::disallowed_methods)]

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use fin_core::CoreError;
use napi::bindgen_prelude::AsyncTask;
use napi::{Env, Task};
use napi_derive::napi;
use serde_json::json;

use crate::{guarded, reject};

/// Whether a probe of `kind` stages its bytes: an SVG (`media.svgCheck`) and a Lottie template
/// (`media.templateCheck`, 6D Task 24: the probe copies the whole dotLottie it read).
pub fn stages(kind: fin_core::AssetKind) -> bool {
    matches!(
        kind,
        fin_core::AssetKind::Svg | fin_core::AssetKind::LottieTemplate
    )
}

/// A stage being written: its private temporary file, renamed over the stage by [`Staging::keep`]
/// and removed otherwise (also when dropped).
pub struct Staging {
    stage: PathBuf,
    tmp: PathBuf,
    file: Option<BufWriter<File>>,
}

fn fail(stage: &Path, e: &std::io::Error) -> CoreError {
    CoreError::new(
        "IO_ERROR",
        format!("the SVG could not be staged for its check: {e}"),
    )
    .with_details(json!({ "path": stage.to_string_lossy() }))
}

impl Staging {
    /// A fresh temporary file beside `stage` (a path `finisherd` chose under its own data).
    pub fn open(stage: &Path) -> Result<Staging, CoreError> {
        let name = stage
            .file_name()
            .ok_or_else(|| fail(stage, &std::io::Error::other("no file name")))?;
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
        let file = opts.open(&tmp).map_err(|e| fail(stage, &e))?;
        Ok(Staging {
            stage: stage.to_path_buf(),
            tmp,
            file: Some(BufWriter::with_capacity(1 << 20, file)),
        })
    }

    /// Where the probe copies an SVG's bytes.
    pub fn writer(&mut self) -> &mut dyn Write {
        self.file.as_mut().expect("open until kept or dropped")
    }

    /// The bytes written are the stage (`svg`: the probe found a kind it stages, [`stages`]),
    /// else nothing is kept.
    pub fn keep(mut self, svg: bool) -> Result<(), CoreError> {
        let Some(file) = self.file.take() else {
            return Ok(());
        };
        if !svg {
            drop(file);
            let _ = std::fs::remove_file(&self.tmp);
            return Ok(());
        }
        let done = file
            .into_inner()
            .map_err(|e| e.into_error())
            .and_then(|f| fin_store::fsio::sync_file(&f))
            .and_then(|()| std::fs::rename(&self.tmp, &self.stage));
        if let Err(e) = done {
            let _ = std::fs::remove_file(&self.tmp);
            return Err(fail(&self.stage, &e));
        }
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        if self.file.take().is_some() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// The BLAKE3 (hex) of the staged file at `stage`, streamed: the key of `media.svgCheck`'s and
/// `media.templateCheck`'s verdicts (6D Decision 29, owner 2026-11-17: the whole file's hash, not
/// the probe's sampled fingerprint). `stage` is a copy under the server's own data that only
/// `finisherd` writes (looks also hash an SVG's original, only to skip bytes with a kept
/// refusal); it is opened without following a link and without blocking (Unix), and a missing or
/// unreadable one, or anything but a regular file (a FIFO, a device), is `IO_ERROR`.
#[cfg_attr(test, allow(dead_code))] // called from JS only
#[napi(catch_unwind)]
pub fn staged_blake3(stage: String) -> AsyncTask<StagedBlake3> {
    AsyncTask::new(StagedBlake3 {
        stage: stage.into(),
    })
}

#[cfg_attr(test, allow(dead_code))] // called from JS only
pub struct StagedBlake3 {
    stage: PathBuf,
}

/// [`staged_blake3`]'s work.
#[cfg_attr(test, allow(dead_code))] // called from JS only
fn blake3_of(stage: &Path) -> std::result::Result<String, CoreError> {
    let read = |stage: &Path| -> std::io::Result<String> {
        let mut opts = OpenOptions::new();
        opts.read(true);
        // Never blocks on a FIFO or a device (`O_NONBLOCK`), and hashes only a regular file.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut opts,
            libc::O_NOFOLLOW | libc::O_NONBLOCK,
        );
        let mut file = opts.open(stage)?;
        if !file.metadata()?.is_file() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        Ok(hasher.finalize().to_hex().to_string())
    };
    read(stage).map_err(|e| {
        CoreError::new(
            "IO_ERROR",
            format!("the staged copy could not be hashed: {e}"),
        )
        .with_details(json!({ "path": stage.to_string_lossy() }))
    })
}

impl Task for StagedBlake3 {
    type Output = String;
    type JsValue = String;

    fn compute(&mut self) -> napi::Result<String> {
        guarded(|| blake3_of(&self.stage).map_err(reject), || {})
    }

    fn resolve(&mut self, _env: Env, output: String) -> napi::Result<String> {
        Ok(output)
    }
}
