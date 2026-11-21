//! What a media file's new probe changes that `asset.update` refuses for a client (plan 7G
//! OD12, as the owner corrected it on 2026-11-18): 6E's automatic refresh keys on these
//! reasons and, on one, offers to import the file as a new asset or keep the old one.
//!
//! - `streamsMissing {streams}`: a video or an audio stream the asset had is gone;
//! - `frameRateChanged {from, to}`: the video stream's frame rate;
//! - `layoutChanged {what, from, to}`: `dimensions` (the coded `{width, height}`), `rotation`
//!   (degrees, compared only when both probes know it: an asset probed before schema 5 does
//!   not) or `channelLayout` (the channel count: the probe carries no layout beyond it).
//!
//! The audio rate may change, and so may the pixel aspect, as may a stream the asset lacked.
//! The first change found, in that order, is the one reported.

use serde_json::{Value, json};

use crate::model::{AudioInfo, VideoInfo};

/// A refused change: the reason, a sentence for the message and the reason's details.
pub(crate) struct Refused {
    pub reason: &'static str,
    pub what: String,
    pub details: Value,
}

fn layout(what: &str, from: Value, to: Value, said: String) -> Refused {
    Refused {
        reason: "layoutChanged",
        what: said,
        details: json!({ "what": what, "from": from, "to": to }),
    }
}

/// The first refused change from (`video`, `audio`) to (`new_video`, `new_audio`), if any.
pub(crate) fn changed(
    (video, audio): (Option<&VideoInfo>, Option<&AudioInfo>),
    (new_video, new_audio): (Option<&VideoInfo>, Option<&AudioInfo>),
) -> Option<Refused> {
    let mut lost = Vec::new();
    if video.is_some() && new_video.is_none() {
        lost.push("video");
    }
    if audio.is_some() && new_audio.is_none() {
        lost.push("audio");
    }
    if !lost.is_empty() {
        return Some(Refused {
            reason: "streamsMissing",
            what: format!("lacks the {} stream", lost.join(" and ")),
            details: json!({ "streams": lost }),
        });
    }
    if let (Some(v), Some(n)) = (video, new_video) {
        if v.rate != n.rate {
            return Some(Refused {
                reason: "frameRateChanged",
                what: format!("runs at {} fps, not {}", n.rate, v.rate),
                details: json!({ "from": v.rate, "to": n.rate }),
            });
        }
        if (v.width, v.height) != (n.width, n.height) {
            let size = |x: &VideoInfo| json!({ "width": x.width, "height": x.height });
            let said = format!("is {}×{}, not {}×{}", n.width, n.height, v.width, v.height);
            return Some(layout("dimensions", size(v), size(n), said));
        }
        if let (Some(r), Some(nr)) = (v.rotation, n.rotation)
            && r != nr
        {
            let (r, nr) = (r.degrees(), nr.degrees());
            let said = format!("is rotated {nr}°, not {r}°");
            return Some(layout("rotation", json!(r), json!(nr), said));
        }
    }
    if let (Some(a), Some(n)) = (audio, new_audio)
        && a.channels != n.channels
    {
        let said = format!("has {} audio channels, not {}", n.channels, a.channels);
        return Some(layout(
            "channelLayout",
            json!(a.channels),
            json!(n.channels),
            said,
        ));
    }
    None
}
