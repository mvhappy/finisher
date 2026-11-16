//! `fin media caps` (plan 6A Task 13; v2, 6B-1 Task 8): what the server's media worker can do
//! on this machine, from `media.capabilities` v2 (the capability probe's report): `{codecs:
//! [{codec, profile, bitDepth, decode, encode, backends: [{name, class, direction, hw}],
//! guidance?}], audio: [...], encoders: [{backend, class, codec, hw, intraOnly, intraFps?,
//! sessionLimit?, adapter?}], excluded?: [{backend, class, codec, reason, code}], dropped?:
//! [{backend, class, codec, reason}], provisional?, gpu, worker}`, plus `guidance`: one line
//! per gap (`"<codec> <profile> <depth>-bit: <code>[ <batch>]: <fix>"`) and per encoder and
//! decoder the probe left out (no job opens those: the server hands each job the list). `decode` and `encode` are `hw`, `sw` or `none`;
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

#[derive(Debug, Clone, Subcommand)]
pub enum MediaCmd {
    /// Codecs, GPU and worker versions of this machine's media worker.
    Caps,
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
        MediaCmd::Caps => {
            if backend.dry_run_only() {
                return Err(unavailable(
                    json!({ "mode": "offline", "operation": "media.capabilities" }),
                )
                .with_fix("fin media caps asks the server: start finisherd and run it again"));
            }
            let mut doc = backend.server_call("media.capabilities", json!({}))?;
            let lines = guidance_lines(&doc);
            if let Value::Object(m) = &mut doc {
                m.insert("guidance".into(), json!(lines));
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
        .chain(rows("audio").into_iter().map(|r| ("audio", r)))
    {
        let name = match (kind, row["profile"].as_str(), row["bitDepth"].as_u64()) {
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
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guidance_lines_name_the_row_the_code_and_the_fix() {
        let doc = json!({
            "codecs": [
                { "codec": "h264", "profile": "high", "bitDepth": 8, "decode": "none",
                  "guidance": [{ "code": "laterBatch", "batch": "6B-2", "fix": "VA-API" },
                               { "code": "codecPlugin", "fix": "the plugin exports it" }] },
                { "codec": "av1", "profile": "main", "bitDepth": 8, "decode": "sw" }
            ],
            "audio": [{ "codec": "aac", "guidance": [{ "code": "laterBatch", "batch": "6C", "fix": "OS AAC" }] }],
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
}
