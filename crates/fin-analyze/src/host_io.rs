//! The SDK's `Host` as the pipeline's seams (plan 8C Task 26, over Task 12's `JobIo` and
//! `Engines`) and the binary's analyzer entry ([`serve`]).
//!
//! [`HostIo`] maps `JobIo` one to one onto [`Host`]: `media.pcm`, a whole-file read under a
//! handle, the declared-size output in `out/`, cancel and progress. **Progress** goes straight
//! to the host: the sink ([`sink`]) is the SDK's [`ProgressSink`], which writes the `progress`
//! line from whichever thread calls it. The pipeline's ticker calls it from its own thread
//! under its lock while the job's thread may be blocked in a model call for longer than the
//! cadence, so nothing here may queue a report for the job's thread (that would stall the
//! reports, and a sink that waited on the job's thread would deadlock; `progress::Sink`'s
//! contract). A `vad` report is in seconds of input, the others in items (chunks; `assemble`
//! 0 or 1).

use fin_plugin_api::protocol::calls_analysis::{MediaPcm, MediaPcmReply};
use fin_plugin_sdk::analyzer::unknown_analyzer;
use fin_plugin_sdk::onnx::Onnx;
use fin_plugin_sdk::prelude::*;

use crate::engines::OnnxEngines;
use crate::onnx_sessions::Models;
use crate::progress::{Phase, Progress, Sink};
use crate::speech::{self, JobIo, Options};

/// The job's host side through the SDK.
pub struct HostIo<'h> {
    host: &'h Host,
}

impl<'h> HostIo<'h> {
    pub fn new(host: &'h Host) -> HostIo<'h> {
        HostIo { host }
    }
}

impl JobIo for HostIo<'_> {
    fn pcm(&mut self, req: &MediaPcm) -> Result<MediaPcmReply, PluginError> {
        self.host.media_pcm(req)
    }

    fn read(&mut self, handle: &str, path: &str, cap: u64) -> Result<Vec<u8>, PluginError> {
        self.host.read_whole(handle, path, cap)
    }

    fn output(&mut self, name: &str, bytes: &[u8]) -> Result<(), PluginError> {
        self.host.write_output(name, bytes)
    }

    fn cancelled(&self) -> bool {
        self.host.cancelled()
    }

    fn progress(&self) -> Sink {
        sink(self.host.progress_sink())
    }
}

/// The pipeline's reports as `progress` messages, written by the calling thread.
pub fn sink(to: ProgressSink) -> Sink {
    std::sync::Arc::new(move |p: Progress| {
        let (done, total, unit) = match p.phase {
            Phase::Vad => (
                p.done as f64 / 1000.0,
                p.total as f64 / 1000.0,
                ProgressUnit::Seconds,
            ),
            _ => (p.done as f64, p.total as f64, ProgressUnit::Items),
        };
        to.send(done, Some(total), unit, Some(p.phase.name()));
    })
}

/// Runs `call` (the binary's [`Plugin::analyzer`]): `speech` on ONNX Runtime from the job's
/// `runtime:onnxruntime` and its `model:<id>` handles; any other analyzer is the SDK's
/// `unknownAnalyzer`.
pub fn serve(
    host: &Host,
    call: &AnalyzerCall,
    opts: Options,
) -> Result<AnalyzeResult, PluginError> {
    if call.analyzer() != speech::ANALYZER {
        return Err(unknown_analyzer(call.analyzer()));
    }
    let onnx = Onnx::init_from(host)?;
    let models = Models {
        onnx,
        roots: host.roots(),
        handles: &host.context().handles,
    };
    let mut engines = OnnxEngines::new(models, &call.run.models);
    let mut io = HostIo::new(host);
    engines.load_vocabularies(&mut io)?;
    speech::run(&mut io, &mut engines, &call.run, opts)
}
