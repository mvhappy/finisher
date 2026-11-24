//! `originalMatches` (#583): whether the file at an absolute path is the one a manifest records
//! (`{size, mtimeNs, fileId?}`, `Expect`'s own serde form, no device), judged by the look
//! worker's own opener (`fin_library::open_absolute`: the same path split and opener as
//! `fin-workers`' `open_original`). finisherd asks before it uses a font asset file for an SVG's faces, so a file the worker
//! would refuse (on Windows a ReFS 128-bit id, more than Node's file index shows; a handle
//! without an id, matched by size and mtime alone) is judged alike on both sides. On the libuv
//! pool: a stuck network mount never blocks the event loop. Never rejects: any failure is `false`.

use std::path::PathBuf;

use fin_library::types::Expect;
use napi::bindgen_prelude::*;
use napi_derive::napi;

use super::locate::deny_dataless;

/// Whether `path` opens as the file `recorded` (JSON) describes; `false` for anything else
/// (a recorded form the worker would not parse, a placeholder, a link, another file).
fn matches_recorded(path: &std::path::Path, recorded: &str) -> bool {
    let Ok(expect) = serde_json::from_str::<Expect>(recorded) else {
        return false;
    };
    if expect.dev.is_some() || deny_dataless().is_err() {
        return false;
    }
    fin_library::open_absolute(path, &expect, false).is_ok()
}

/// [`matches_recorded`] on the libuv pool.
pub struct OriginalMatchTask {
    path: PathBuf,
    recorded: String,
}

impl Task for OriginalMatchTask {
    type Output = bool;
    type JsValue = bool;

    fn compute(&mut self) -> Result<bool> {
        let (path, recorded) = (&self.path, &self.recorded);
        Ok(std::panic::catch_unwind(|| matches_recorded(path, recorded)).unwrap_or(false))
    }

    fn resolve(&mut self, _env: Env, output: bool) -> Result<bool> {
        Ok(output)
    }
}

/// Resolves whether the file at `path` (absolute) is the one `recordedJson` records
/// (`{size, mtimeNs, fileId?}` as a manifest's original carries them), as the look worker's
/// opener judges it. Never rejects.
#[napi(catch_unwind)]
pub fn original_matches(path: String, recorded_json: String) -> AsyncTask<OriginalMatchTask> {
    AsyncTask::new(OriginalMatchTask {
        path: path.into(),
        recorded: recorded_json,
    })
}
