//! `fin look --at <t>[,<t>…] [--out <dir>] [--size WxH] [--originals] [--no-wait]` (plan 6A Task 13): PNG
//! frames of a timeline, rendered by a `media.look` job on the server's media worker
//! (`media.look`). `fin` links no media crate: it resolves the times, sends the request and
//! prints the answer.
//!
//! - Times are typed as anywhere else (`12.4s`, `00:12.4`, `f300` at the timeline's rate, `62/5`)
//!   and echoed resolved (`at`, canonical rationals). `--timeline` (the global flag) picks the
//!   timeline (default the first), `--branch` the branch.
//! - Output: `{timeline, at, frames: [{at, file, width, height, plan, source, proxyFallbacks?,
//!   notices?}], skipped, adapter, stats}`. Layers a frame left out (a caption in 6A, a codec
//!   this machine lacks) are in `skipped`, each with a `code`; that is information, not a
//!   failure (exit 0, spec §2.7).
//!   A time past the timeline's end is `INVALID_RANGE`.
//! - `--no-wait` answers `{timeline, at, job}` at once; the result is the job's: `fin wait
//!   <job.id>` waits for it and `fin job show <job.id>` reads it (its `result` is the
//!   `LookResult`).
//! - A layer reads its asset's `1080` proxy when the media cache holds one (through the
//!   original's sample table: the same frame, within the proxy's quality; plan 6B-1 Task 16);
//!   `--originals` reads originals only. Each frame says which it read: `source` is `proxy` or
//!   `original`, and `proxyFallbacks` names the assets whose listed proxy could not be read.
//!   An original that is gone is drawn from its proxy (never in an export), and the frame's
//!   `notices` say so: `{asset, reason: "originalOffline", message: "original offline, using
//!   proxy"}` (owner answer 4, spec 6 §26.7); with `--originals` it is skipped as missing.
//! - With no `--size` the frame is the timeline's resolution scaled down, keeping the aspect,
//!   to fit the model's image limit (2000 px on the long side, `packages/contracts/images.json`;
//!   the short side rounded half up, at least 1), so the model is shown it without a second
//!   call (#331); a timeline that fits is drawn at its own size, as the server draws without a
//!   size. A named `--size` is sent as given. The fit is from the snapshot `fin` reads; a
//!   resolution changed between that read and the server's is drawn at the size computed from
//!   the first (the RPC is unchanged: it draws the size it is sent).
//! - `--out` is a folder (relative to the current directory); without it the frames go to
//!   `workspace/shared/look/` of the project. It needs `project.write`.

use clap::Args;
use fin_core::CoreError;
use fin_core::model::Resolution;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Globals, target_branch};
use crate::addr;
use crate::backend::Backend;
use crate::output::{unavailable, usage};

/// Frames of a timeline at some times, as PNG files.
#[derive(Debug, Clone, Args, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookArgs {
    /// One or more times, comma-separated (1 to 64).
    #[arg(long, value_name = "t[,t…]", allow_hyphen_values = true)]
    pub at: String,
    /// The folder for the files (default: workspace/shared/look/ of the project).
    #[arg(long, value_name = "dir")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// The frame size, e.g. 960x540 (default: the timeline's resolution, scaled down to at
    /// most 2000 px on its long side, keeping the aspect; name a size for a larger frame).
    #[arg(long, value_name = "WxH")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// Read the originals only: no layer reads a proxy (default: the `1080` proxy when the
    /// cache holds one; each frame's `source` says which was read).
    #[arg(long)]
    #[serde(default)]
    pub originals: bool,
    /// Answer `{job}` at once instead of waiting for the frames.
    #[arg(long = "no-wait")]
    #[serde(default)]
    pub no_wait: bool,
}

fn bad_size(input: &str) -> CoreError {
    usage(
        format!("--size {input:?} is not WxH"),
        json!({ "input": input, "field": "size" }),
        "write the size as <width>x<height> in pixels, e.g. 960x540",
    )
}

/// `WxH`, each side a whole number (the server checks the range).
fn parse_size(input: &str) -> Result<Value, CoreError> {
    let (w, h) = input
        .split_once(['x', 'X'])
        .ok_or_else(|| bad_size(input))?;
    let side = |s: &str| s.parse::<u32>().map_err(|_| bad_size(input));
    Ok(json!({ "width": side(w)?, "height": side(h)? }))
}

/// `(width, height)` scaled down so the long side is `max`, keeping the aspect (the short side
/// rounded half up, at least 1); `None` when the frame already fits (#331).
fn fit_size(width: u32, height: u32, max: u32) -> Option<(u32, u32)> {
    let (long, short) = (u64::from(width.max(height)), u64::from(width.min(height)));
    if long <= u64::from(max) {
        return None;
    }
    let m = u64::from(max);
    let scaled = ((2 * short * m + long) / (2 * long)).max(1);
    let scaled = u32::try_from(scaled).unwrap_or(max);
    Some(if width >= height {
        (max, scaled)
    } else {
        (scaled, max)
    })
}

/// The `size` a look sends: the named one, else the timeline's resolution fitted inside the
/// model's image limit (`None`: the timeline's own, as the server draws without a size).
fn look_size(named: Option<&str>, res: Resolution) -> Result<Option<Value>, CoreError> {
    if let Some(size) = named {
        return parse_size(size).map(Some);
    }
    Ok(fit_size(res.width, res.height, crate::images::max_side())
        .map(|(w, h)| json!({ "width": w, "height": h })))
}

pub fn run(backend: &dyn Backend, globals: &Globals, a: &LookArgs) -> Result<Value, CoreError> {
    if backend.dry_run_only() {
        return Err(
            unavailable(json!({ "mode": "offline", "operation": "media.look" }))
                .with_fix("fin look renders on the server: start finisherd and run it again"),
        );
    }
    let branch = target_branch(backend, globals)?;
    let snap = backend.snapshot(&branch)?;
    let tl = addr::timeline(&snap.project, globals.timeline.as_deref())?;
    let mut at = Vec::new();
    for t in a.at.split(',') {
        at.push(addr::time_at(tl.rate, "at", t.trim())?);
    }
    let mut payload = json!({ "branch": branch, "timeline": tl.id, "at": at, "wait": !a.no_wait });
    if let Some(out) = &a.out {
        payload["out"] = json!(
            crate::paths::resolve_checked_str(out)?
                .display()
                .to_string()
        );
    }
    if let Some(size) = look_size(a.size.as_deref(), tl.resolution)? {
        payload["size"] = size;
    }
    if a.originals {
        payload["originals"] = json!(true);
    }
    let mut answer = backend.project_call("media.look", payload)?;
    if let Some(m) = answer.as_object_mut() {
        m.insert("timeline".into(), json!(tl.id));
        m.insert("at".into(), json!(at));
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    use fin_core::model::Resolution;

    #[test]
    fn sizes_are_width_x_height() {
        assert_eq!(
            parse_size("960x540").unwrap(),
            json!({ "width": 960, "height": 540 })
        );
        assert_eq!(parse_size("1X2").unwrap()["height"], 2);
        for bad in ["960", "x", "960x", "0.5x1", "-1x2", "axb"] {
            assert_eq!(parse_size(bad).unwrap_err().code, "USAGE", "{bad}");
        }
    }

    #[test]
    fn a_default_look_fits_the_model_limit_keeping_the_aspect() {
        assert_eq!(fit_size(3840, 2160, 2000), Some((2000, 1125)));
        assert_eq!(fit_size(4096, 2160, 2000), Some((2000, 1055)));
        assert_eq!(fit_size(2160, 3840, 2000), Some((1125, 2000)));
        assert_eq!(fit_size(2001, 2001, 2000), Some((2000, 2000)));
        // An exact half rounds up (not to even): 2001 * 2000 / 4000 = 1000.5.
        assert_eq!(fit_size(4000, 2001, 2000), Some((2000, 1001)));
        assert_eq!(fit_size(8192, 1, 2000), Some((2000, 1)));
        assert_eq!(fit_size(1, 8192, 2000), Some((1, 2000)));
        assert_eq!(fit_size(2000, 1125, 2000), None);
        assert_eq!(fit_size(1920, 1080, 2000), None);
        assert_eq!(fit_size(u32::MAX, u32::MAX - 1, 2000), Some((2000, 2000)));
    }

    #[test]
    fn the_size_sent_is_the_named_one_else_the_fitted_one() {
        let uhd = Resolution {
            width: 3840,
            height: 2160,
        };
        let hd = Resolution {
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            look_size(None, uhd).unwrap(),
            Some(json!({ "width": 2000, "height": 1125 }))
        );
        assert_eq!(look_size(None, hd).unwrap(), None);
        assert_eq!(
            look_size(Some("3000x10"), uhd).unwrap(),
            Some(json!({ "width": 3000, "height": 10 }))
        );
        assert_eq!(look_size(Some("wide"), uhd).unwrap_err().code, "USAGE");
    }
}
