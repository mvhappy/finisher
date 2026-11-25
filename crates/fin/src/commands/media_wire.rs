//! The media job results as `fin`'s answers name them (#771, the second sanctioned pre-release
//! pass; arch D39, agent spec §11.2). A worker's result is stored in its job row as the worker
//! wrote it: stored shapes never change, so where `fin` answers from a job's stored result
//! (`fin listen`, which follows its job, and `fin render --json`, the job's report) each key that
//! broke one type per key across the outputs is renamed here, as the server renames the answers
//! it sends (`apps/finisherd/src/media/wire-names.ts`). A key is renamed only where the old one is
//! there, so a value already in its wire form passes unchanged.

use serde_json::Value;

/// `v`'s members named in `names` renamed (`from`, `to`), when `v` is an object.
pub fn rename(v: &mut Value, names: &[(&str, &str)]) {
    let Value::Object(m) = v else { return };
    for (from, to) in names {
        if let Some(x) = m.remove(*from) {
            m.insert((*to).into(), x);
        }
    }
}

fn each(v: &mut Value, f: impl Fn(&mut Value)) {
    for x in v.as_array_mut().into_iter().flatten() {
        f(x);
    }
}

/// A job's worker diagnostics (`JobMedia`): the frame-size bucket as `resolutionClass`
/// (`resolution` is a frame size elsewhere).
pub fn job_media(stats: &mut Value) {
    if let Some(m) = stats.get_mut("media") {
        rename(m, &[("resolution", "resolutionClass")]);
    }
}

/// One mix's statistics (`ListenStats`): `loudnessRange`, and the first clipped sample's
/// timeline position as `firstPosition` (a key ending in `At` is a wall-clock time).
fn listen_stats(s: &mut Value) {
    rename(s, &[("range", "loudnessRange")]);
    if let Some(c) = s.get_mut("clipped") {
        rename(c, &[("firstAt", "firstPosition")]);
    }
}

/// A `ListenResult` as `fin listen --json` answers it: the statistics, a note's item speed as
/// `itemSpeed` (`speed` is a number elsewhere) and the job's diagnostics.
pub fn listen(r: &mut Value) {
    if let Some(m) = r.get_mut("mix") {
        listen_stats(m);
    }
    if let Some(t) = r.get_mut("tracks") {
        each(t, |t| {
            if let Some(s) = t.get_mut("stats") {
                listen_stats(s);
            }
        });
    }
    if let Some(n) = r.get_mut("notes") {
        each(n, |n| rename(n, &[("speed", "itemSpeed")]));
    }
    if let Some(s) = r.get_mut("stats") {
        job_media(s);
    }
}

/// A loudness measurement (`LoudnessMeasured`): its range as `loudnessRange`.
fn measured(m: &mut Value) {
    rename(m, &[("range", "loudnessRange")]);
}

/// An `ExportReport` as `fin render --json` answers it, after #571's `dimensions` and
/// `templateRef`: the template's `templateVersion`; the tracks' encoder as `encoderName`, the
/// video's profile as `codecProfile`, the audio's sample rate as `sampleRate` and its loudness
/// as `measuredBefore`, `measuredAfter` and `loudnessTarget`; the digests of the plan and the
/// mix as `planDigest` and `mixDigest`.
pub fn render_report(r: &mut Value) {
    if let Some(t) = r.get_mut("templateRef") {
        rename(t, &[("version", "templateVersion")]);
    }
    if let Some(v) = r.get_mut("video") {
        rename(
            v,
            &[("encoder", "encoderName"), ("profile", "codecProfile")],
        );
    }
    if let Some(a) = r.get_mut("audio") {
        rename(a, &[("encoder", "encoderName"), ("rate", "sampleRate")]);
        if let Some(l) = a.get_mut("loudness") {
            rename(
                l,
                &[
                    ("before", "measuredBefore"),
                    ("after", "measuredAfter"),
                    ("target", "loudnessTarget"),
                ],
            );
            for k in ["measuredBefore", "measuredAfter"] {
                if let Some(m) = l.get_mut(k) {
                    measured(m);
                }
            }
        }
    }
    if let Some(d) = r.get_mut("digests") {
        rename(d, &[("plan", "planDigest"), ("mix", "mixDigest")]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_stored_listen_result_reads_with_the_wire_names() {
        let stats = json!({ "range": 0.4, "clipped": { "samples": 3, "firstAt": "3/2" } });
        let mut r = json!({
            "mix": stats.clone(),
            "tracks": [{ "track": "t1", "stats": stats }],
            "notes": [{ "code": "STRETCH_EXTREME", "item": "c1", "speed": "8" }],
            "stats": { "sourcesDecoded": 1, "sourcesFromCache": 0, "media": { "resolution": "hd1080" } },
        });
        listen(&mut r);
        let wire =
            json!({ "loudnessRange": 0.4, "clipped": { "samples": 3, "firstPosition": "3/2" } });
        assert_eq!(
            r,
            json!({
                "mix": wire.clone(),
                "tracks": [{ "track": "t1", "stats": wire }],
                "notes": [{ "code": "STRETCH_EXTREME", "item": "c1", "itemSpeed": "8" }],
                "stats": { "sourcesDecoded": 1, "sourcesFromCache": 0, "media": { "resolutionClass": "hd1080" } },
            })
        );
        let again = r.clone();
        listen(&mut r);
        assert_eq!(r, again, "a value in its wire form passes unchanged");
    }

    #[test]
    fn a_stored_export_report_reads_with_the_wire_names() {
        let m = json!({ "integrated": -14.0, "range": 3.5 });
        let mut r = json!({
            "templateRef": { "name": "youtube-1080p", "version": 2 },
            "video": { "codec": "h264", "profile": "high", "encoder": "x", "class": "software", "hw": false, "bitrate": 1 },
            "audio": { "codec": "aac", "encoder": "y", "rate": 48000, "channels": 2, "bitrate": 1, "priming": 0,
                "loudness": { "before": m.clone(), "after": m, "gainDb": 0.0, "limited": false, "target": { "integrated": -14.0 } } },
            "digests": { "plan": "p", "render": "r", "mix": "x" },
        });
        render_report(&mut r);
        let w = json!({ "integrated": -14.0, "loudnessRange": 3.5 });
        assert_eq!(
            r,
            json!({
                "templateRef": { "name": "youtube-1080p", "templateVersion": 2 },
                "video": { "codec": "h264", "codecProfile": "high", "encoderName": "x", "class": "software", "hw": false, "bitrate": 1 },
                "audio": { "codec": "aac", "encoderName": "y", "sampleRate": 48000, "channels": 2, "bitrate": 1, "priming": 0,
                    "loudness": { "measuredBefore": w.clone(), "measuredAfter": w, "gainDb": 0.0, "limited": false, "loudnessTarget": { "integrated": -14.0 } } },
                "digests": { "planDigest": "p", "render": "r", "mixDigest": "x" },
            })
        );
    }
}
