//! `fin look --at <t>[,<t>…] [--out <dir>] [--size WxH] [--originals] [--no-wait]` (plan 6A Task 13): PNG
//! frames of a timeline, rendered by a `media.look` job on the server's media worker
//! (`media.look`). `fin` links no media crate: it resolves the times, sends the request and
//! prints the answer.
//!
//! - Times are typed as anywhere else (`12.4s`, `00:12.4`, `f300` at the timeline's rate, `62/5`)
//!   and echoed resolved (`times`, canonical rationals). `--timeline` (the global flag) picks
//!   the timeline (default the first), `--branch` the branch.
//! - Output: `{kind: "drawn", timeline, times, stills: [{at, path, width, height, planDigest,
//!   source, proxyFallbacks?, notices?}], skipped, adapter, stats}` (#571: the `LookResult`'s
//!   `frames` are `stills`; #771: a frame's `file` and `plan` are `path` and `planDigest`, the
//!   adapter's `device` is `deviceId`, the diagnostics' `resolution` is `resolutionClass`). Layers a frame left out (a caption in 6A, a codec this machine lacks) are in
//!   `skipped`, each with a `code`; that is information, not a failure (exit 0, spec §2.7).
//!   A time past the timeline's end is `INVALID_RANGE`.
//! - `--no-wait` answers `{kind: "queued", timeline, times, job}` at once, `job` the job's id;
//!   the result is the job's: `fin wait <job>` waits for it and `fin job show <job>` reads it
//!   (its `result` is the `LookResult` as stored, with `frames`, `file` and `plan`).
//! - A layer reads its asset's `1080` proxy when the media cache holds one (through the
//!   original's sample table: the same frame, within the proxy's quality; plan 6B-1 Task 16);
//!   `--originals` reads originals only. Each frame says which it read: `source` is `proxy` or
//!   `original`, and `proxyFallbacks` names the assets whose listed proxy could not be read.
//!   An original that is gone is drawn from its proxy (never in an export), and the frame's
//!   `notices` say so: `{asset, reason: "originalOffline", message: "original offline, using
//!   proxy"}` (owner answer 4, spec 6 §26.7); with `--originals` it is skipped as missing.
//! - With no `--size` the frame is the timeline's resolution scaled down, keeping the aspect,
//!   to fit the model's image limits (#331, #362): at most 2000 px on the long side
//!   (`packages/contracts/images.json`) and at most 1,266,000 pixels (about 1.3 MP,
//!   `images::DEFAULT_FRAME_MAX_PIXELS`), the long side the largest that fits both and the short
//!   side rounded half up, at least 1 (1920x1080 and 3840x2160 → 1500x844). The worker writes an
//!   opaque frame as RGB, so a default frame is under the loop's 3.75 MiB byte cap whatever it
//!   shows, and the model is shown it without a second call. A timeline within both is drawn at
//!   its own size, as the server draws without a size. A named `--size` is sent as given. The
//!   fit is from the snapshot `fin` reads; a resolution changed between that read and the
//!   server's is drawn at the size computed from the first (the RPC is unchanged: it draws the
//!   size it is sent).
//! - `--out` is a folder (relative to the current directory); without it the frames go to
//!   `workspace/shared/look/` of the project, or to the server's held-frames folder while the
//!   owner withholds frames from agents for the project (#365), where an agent may not name one.
//!   It needs `project.write`.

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
    /// The folder for the files (default: workspace/shared/look/ of the project; while frames are
    /// withheld from agents, a server-only folder, and an agent may not name one).
    #[arg(long, value_name = "dir")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub out: Option<String>,
    /// The frame size, e.g. 960x540 (default: the timeline's resolution, scaled down to at
    /// most 2000 px on its long side and about 1.3 megapixels, keeping the aspect, so 1920x1080
    /// and 3840x2160 give 1500x844; name a size for a larger frame).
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

/// `(width, height)` scaled down, keeping the aspect, to the largest size whose long side is at
/// most `max_side` and whose area is at most `max_pixels` (#331, #362): the long side `Lf` is
/// the largest in `1..=min(max_side, L)` with `Lf * short(Lf) <= max_pixels`, the short side
/// `short(Lf)` rounded half up, at least 1 (integers only). `None` when the frame already fits
/// both, drawn at its own size. Never scales up.
fn fit_size(width: u32, height: u32, max_side: u32, max_pixels: u32) -> Option<(u32, u32)> {
    let (l, s) = (u64::from(width.max(height)), u64::from(width.min(height)));
    let short = |lf: u64| ((2 * s * lf + l) / (2 * l)).max(1);
    let fits = |lf: u64| lf * short(lf) <= u64::from(max_pixels);
    let top = l.min(u64::from(max_side).max(1));
    if top == l && fits(l) {
        return None;
    }
    // `lf * short(lf)` grows with `lf`, and `lf = 1` always fits (`short(1)` is 1).
    let (mut lo, mut hi) = (1, top);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if fits(mid) { lo = mid } else { hi = mid - 1 }
    }
    let (lf, sf) = (lo as u32, short(lo) as u32);
    Some(if width >= height { (lf, sf) } else { (sf, lf) })
}

/// The `size` a look sends: the named one, else the timeline's resolution fitted inside the
/// model's image limits (`None`: the timeline's own, as the server draws without a size).
fn look_size(named: Option<&str>, res: Resolution) -> Result<Option<Value>, CoreError> {
    if let Some(size) = named {
        return parse_size(size).map(Some);
    }
    Ok(fit_size(
        res.width,
        res.height,
        crate::images::max_side(),
        crate::images::DEFAULT_FRAME_MAX_PIXELS,
    )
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
    // The head the job drew (#688; queued, the head the server read as it submitted the job).
    // A server before #688 names none: the answer says the snapshot's, which the stills are of
    // or come after, and marks no read, as `--no-wait` marks none.
    let drawn = answer["rev"].as_u64();
    let rev = drawn.unwrap_or(snap.rev);
    let queued = answer.get("job").is_some_and(Value::is_string);
    if let Some(m) = answer.as_object_mut() {
        // `--no-wait`: the job drawing them, by its id (#571 item 4); else the frames. `kind`
        // says which (#571).
        m.insert(
            "kind".into(),
            json!(if queued { "queued" } else { "drawn" }),
        );
        m.insert("timeline".into(), json!(tl.id));
        m.insert("times".into(), json!(at));
        m.insert("rev".into(), json!(rev));
    }
    // A queued look shows nothing yet: it marks no read (`fin wait` is not one).
    match drawn {
        Some(rev) if !queued => Ok(crate::seen::saw_at(
            backend,
            &branch,
            rev,
            snap.generation.as_ref(),
            answer,
        )),
        _ => Ok(answer),
    }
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

    const P: u32 = crate::images::DEFAULT_FRAME_MAX_PIXELS;

    #[test]
    fn a_default_look_fits_the_model_limit_keeping_the_aspect() {
        // The owner's 16:9 case (#362), from 4K and from HD alike, and portrait.
        assert_eq!(fit_size(3840, 2160, 2000, P), Some((1500, 844)));
        assert_eq!(fit_size(1920, 1080, 2000, P), Some((1500, 844)));
        assert_eq!(fit_size(2160, 3840, 2000, P), Some((844, 1500)));
        assert_eq!(fit_size(1080, 1920, 2000, P), Some((844, 1500)));
        // Within both caps: drawn at its own size (no `size` sent).
        assert_eq!(fit_size(1280, 720, 2000, P), None);
        assert_eq!(fit_size(1500, 844, 2000, P), None);
        assert_eq!(fit_size(1501, 844, 2000, P), Some((1500, 843)));
        // The side alone binds a wide frame, as before #362.
        assert_eq!(fit_size(4096, 512, 2000, P), Some((2000, 250)));
        assert_eq!(fit_size(4000, 3000, 2000, P), Some((1299, 974)));
        assert_eq!(fit_size(2000, 2000, 2000, P), Some((1125, 1125)));
        // Near-square portrait rounds to a square: 1125 * 4095 / 4096 = 1124.7 → 1125.
        assert_eq!(fit_size(4095, 4096, 2000, P), Some((1125, 1125)));
        // An exact half rounds up (not to even): 2001 * 2000 / 4000 = 1000.5.
        assert_eq!(fit_size(4000, 2001, 2000, u32::MAX), Some((2000, 1001)));
        assert_eq!(fit_size(8192, 1, 2000, P), Some((2000, 1)));
        assert_eq!(fit_size(1, 8192, 2000, P), Some((1, 2000)));
        assert_eq!(
            fit_size(u32::MAX, u32::MAX - 1, 2000, P),
            Some((1125, 1125))
        );
    }

    #[test]
    fn every_default_fit_is_the_largest_within_both_caps() {
        let short_of = |lf: u64, l: u64, s: u64| ((2 * s * lf + l) / (2 * l)).max(1);
        let sides = (1..=8192u32)
            .step_by(97)
            .chain([2000, 2001, 1500, 1125, 1126, 4095, 4096, 8192]);
        let sides: Vec<u32> = sides.collect();
        for &w in &sides {
            for &h in &sides {
                let (l, s) = (u64::from(w.max(h)), u64::from(w.min(h)));
                let within = l <= 2000 && l * s <= u64::from(P);
                let Some((fw, fh)) = fit_size(w, h, 2000, P) else {
                    assert!(within, "{w}x{h} needs a fit");
                    continue;
                };
                assert!(!within, "{w}x{h} fits as it is");
                // Orientation is kept, a fit that rounds to a square excepted.
                assert!(fw == fh || (w >= h) == (fw >= fh), "{w}x{h} -> {fw}x{fh}");
                let (lf, sf) = (u64::from(fw.max(fh)), u64::from(fw.min(fh)));
                assert!(lf * sf <= u64::from(P), "{w}x{h} -> {fw}x{fh}");
                assert!(lf <= l.min(2000), "{w}x{h} -> {fw}x{fh}");
                assert_eq!(sf, short_of(lf, l, s), "{w}x{h} -> {fw}x{fh}");
                // One more pixel on the long side breaks a cap.
                let next = lf + 1;
                assert!(
                    next > l.min(2000) || next * short_of(next, l, s) > u64::from(P),
                    "{w}x{h} -> {fw}x{fh} is not the largest"
                );
            }
        }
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
        let small = Resolution {
            width: 1280,
            height: 720,
        };
        for res in [uhd, hd] {
            assert_eq!(
                look_size(None, res).unwrap(),
                Some(json!({ "width": 1500, "height": 844 }))
            );
        }
        assert_eq!(look_size(None, small).unwrap(), None);
        // A named size is sent as given, whatever the caps.
        for (named, w, h) in [("2000x1125", 2000, 1125), ("3840x2160", 3840, 2160)] {
            assert_eq!(
                look_size(Some(named), uhd).unwrap(),
                Some(json!({ "width": w, "height": h }))
            );
        }
        assert_eq!(
            look_size(Some("3000x10"), uhd).unwrap(),
            Some(json!({ "width": 3000, "height": 10 }))
        );
        assert_eq!(look_size(Some("wide"), uhd).unwrap_err().code, "USAGE");
    }
}

/// The declared outputs (arch D54, #325).
#[path = "read_out.rs"]
pub mod out;
