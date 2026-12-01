//! `fin media caps` (plan 6A Task 13; v2, 6B-1 Task 8): what the server's media worker can do
//! on this machine, from `media.capabilities` v2 (the capability probe's report): `{codecs:
//! [{codec, codecProfile, bitDepth, decode, encode, backends: [{name, class, direction, hw}],
//! guidance?}], audioCodecs: [...], encoders: [{backend, class, codec, hw, intraOnly, intraFps?,
//! sessionLimit?, adapter?, exportQuality?: {pass, psnr, ssim, at, qualityGuidance?}}],
//! excluded?: [{backend, class, codec, reason, code}], dropped?: [{backend, class, codec,
//! reason}], provisional?, gpu: {…, deviceId, …}, workerInfo}` (#771: the rows' `codecProfile`,
//! `qualityGuidance` and the GPU's `deviceId` are the report's `profile`, `guidance` and
//! `device`), plus `guidance`: one line
//! per gap (`"<codec> <profile> <depth>-bit: <code>[ <batch>]: <fix>"`) and per encoder and
//! decoder the probe left out (no job opens those: the server hands each job the list). `decode`
//! and `encode` are `hw`, `sw`, `none` or `unknown` (only a timeout left the row without a
//! backend, #1018: the answer is `provisional`, asked again);
//! `gpu: null` means no adapter (not even a software one) can be opened, so nothing renders. The
//! server asks a warm worker once and keeps the answer for its run.

use clap::Subcommand;
use fin_core::CoreError;
use serde_json::{Value, json};

use super::Globals;
use super::media_pcm::{self, PcmArgs};
use super::media_probe::{self, ProbeArgs};
use super::media_proxy::{self, ProxyArgs, StatusArgs};
use super::media_thumbs::{self, ThumbsArgs};
use super::media_wave::{self, WaveArgs};
use crate::backend::Backend;
use crate::output::unavailable;

#[derive(Debug, Clone, clap::Args)]
pub struct CapsArgs {
    /// Check the hardware encoders' export quality on this machine again (6E Task 30): the
    /// answer says which job runs it (`requalifying`); `fin media caps` shows the result after.
    #[arg(long)]
    pub requalify: bool,
}

/// The request `fin media caps` sends.
pub fn caps_request(a: &CapsArgs) -> Value {
    if a.requalify {
        json!({ "requalify": true })
    } else {
        json!({})
    }
}

#[derive(Debug, Clone, Subcommand)]
pub enum MediaCmd {
    /// Codecs, GPU and worker versions of this machine's media worker.
    Caps(CapsArgs),
    /// Decode an asset's first frame and read its in-band HDR metadata (6B-1).
    Probe(ProbeArgs),
    /// Make (or find) a 540 or 1080 proxy of a video asset (6B-1).
    Proxy(ProxyArgs),
    /// The state of an asset's proxies, per tier (6B-1).
    Status(StatusArgs),
    /// Thumbnails at source times, or the filmstrip, of a video asset (6B-1).
    Thumbs(ThumbsArgs),
    /// Make (or find) an asset's pcm48 or pcm16m feed (6C).
    Pcm(PcmArgs),
    /// Make (or find) an asset's waveform peaks (6C).
    Wave(WaveArgs),
}

pub fn run(backend: &dyn Backend, globals: &Globals, cmd: &MediaCmd) -> Result<Value, CoreError> {
    match cmd {
        MediaCmd::Probe(a) => media_probe::run(backend, globals, a),
        MediaCmd::Proxy(a) => media_proxy::proxy(backend, globals, a),
        MediaCmd::Status(a) => media_proxy::status(backend, globals, a),
        MediaCmd::Thumbs(a) => media_thumbs::run(backend, globals, a),
        MediaCmd::Pcm(a) => media_pcm::run(backend, globals, a),
        MediaCmd::Wave(a) => media_wave::run(backend, globals, a),
        MediaCmd::Caps(a) => {
            if backend.dry_run_only() {
                return Err(unavailable(
                    json!({ "mode": "offline", "operation": "media.capabilities" }),
                )
                .with_fix("fin media caps asks the server: start finisherd and run it again"));
            }
            let mut doc = backend.server_call("media.capabilities", caps_request(a))?;
            let lines = guidance_lines(&doc);
            if let Value::Object(m) = &mut doc {
                m.insert("guidance".into(), json!(lines));
                // #571: `worker` is a sandbox profile's state elsewhere (`server.status`).
                if let Some(w) = m.remove("worker") {
                    m.insert("workerInfo".into(), w);
                }
            }
            Ok(doc)
        }
    }
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("?")
}

/// One line per guidance entry of the report's video and audio rows, and per encoder and
/// decoder the probe left out (6B-1 Task 8: every gap has its fix).
pub fn guidance_lines(doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let rows = |k: &str| doc[k].as_array().cloned().unwrap_or_default();
    for (kind, row) in rows("codecs")
        .into_iter()
        .map(|r| ("video", r))
        .chain(rows("audioCodecs").into_iter().map(|r| ("audio", r)))
    {
        let name = match (kind, row["codecProfile"].as_str(), row["bitDepth"].as_u64()) {
            ("video", Some(p), Some(d)) => format!("{} {p} {d}-bit", text(&row["codec"])),
            _ => text(&row["codec"]).to_string(),
        };
        for g in row["guidance"].as_array().into_iter().flatten() {
            let batch = g["batch"]
                .as_str()
                .map(|b| format!(" {b}"))
                .unwrap_or_default();
            out.push(format!(
                "{name}: {}{batch}: {}",
                text(&g["code"]),
                text(&g["fix"])
            ));
        }
    }
    for x in rows("excluded") {
        out.push(format!(
            "{} {} encoder left out: {} ({})",
            text(&x["backend"]),
            text(&x["codec"]),
            text(&x["reason"]),
            text(&x["code"])
        ));
    }
    for d in rows("dropped") {
        out.push(format!(
            "{} {} decoder left out: {}",
            text(&d["backend"]),
            text(&d["codec"]),
            text(&d["reason"])
        ));
    }
    // 6E Task 30: a hardware encoder that failed this machine's export quality check.
    for e in rows("encoders") {
        let q = &e["exportQuality"];
        if q["pass"] == false {
            out.push(format!(
                "{} {} export quality failed ({} dB, SSIM {}): {}",
                text(&e["backend"]),
                text(&e["codec"]),
                q["psnr"],
                q["ssim"],
                text(&q["qualityGuidance"]["fix"])
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guidance_lines_name_the_row_the_code_and_the_fix() {
        let doc = json!({
            "codecs": [
                { "codec": "h264", "codecProfile": "high", "bitDepth": 8, "decode": "none",
                  "guidance": [{ "code": "laterBatch", "batch": "6B-2", "fix": "VA-API" },
                               { "code": "codecPlugin", "fix": "the plugin exports it" }] },
                { "codec": "av1", "codecProfile": "main", "bitDepth": 8, "decode": "sw" }
            ],
            "audioCodecs": [{ "codec": "aac", "guidance": [{ "code": "laterBatch", "batch": "6C", "fix": "OS AAC" }] }],
            "excluded": [{ "backend": "mf-hw", "class": "gpu", "codec": "h264", "reason": "hung", "code": "ENCODER_HUNG" }],
            "dropped": [{ "backend": "videotoolbox", "class": "os", "codec": "av1", "reason": "failed" }]
        });
        assert_eq!(
            guidance_lines(&doc),
            [
                "h264 high 8-bit: laterBatch 6B-2: VA-API",
                "h264 high 8-bit: codecPlugin: the plugin exports it",
                "aac: laterBatch 6C: OS AAC",
                "mf-hw h264 encoder left out: hung (ENCODER_HUNG)",
                "videotoolbox av1 decoder left out: failed",
            ]
        );
        assert!(guidance_lines(&json!({})).is_empty());
    }

    #[test]
    fn requalify_asks_again_and_a_failed_check_has_a_line() {
        assert_eq!(caps_request(&CapsArgs { requalify: false }), json!({}));
        assert_eq!(
            caps_request(&CapsArgs { requalify: true }),
            json!({ "requalify": true })
        );
        let doc = json!({ "encoders": [
            { "backend": "mf-hw", "codec": "h264", "exportQuality": { "pass": false, "psnr": 31.5, "ssim": 0.91,
              "at": "2026-11-18T16:00:00Z", "qualityGuidance": { "code": "gpuDriver", "fix": "update the GPU driver" } } },
            { "backend": "mf-ms", "codec": "h264" },
            { "backend": "videotoolbox", "codec": "h264", "exportQuality": { "pass": true, "psnr": 47.0, "ssim": 0.99, "at": "x" } }
        ] });
        assert_eq!(
            guidance_lines(&doc),
            ["mf-hw h264 export quality failed (31.5 dB, SSIM 0.91): update the GPU driver"]
        );
    }
}

/// The declared outputs (arch D54, #325).
#[path = "media_out.rs"]
pub mod out;
