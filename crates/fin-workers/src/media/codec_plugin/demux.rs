//! A demux session over the job's one source file (`media:file`): `demux.open` names the file's
//! read grant, which the helper alone opens; `demux.read` brings its packets out of the helper's
//! ring.

use fin_jobs::JobError;
use fin_plugin_api::protocol::codec::{
    CodecOutput, CodecRequest, DemuxOpen, DemuxRead, DemuxStream,
};

use super::encode::packets_of;
use super::{CodecPlugin, Ended, Packet, helper_failed, unexpected};

/// An open demuxer of the helper's; closed by [`PluginDemuxer::close`] or its drop.
pub struct PluginDemuxer {
    plugin: CodecPlugin,
    session: u32,
    container: String,
    streams: Vec<DemuxStream>,
    ended: Ended,
    closed: bool,
}

impl CodecPlugin {
    /// `demux.open {file}`: `file` is the name of the job's read grant of its source file (as
    /// 5C named it, `in/…`), never a path; the helper refuses any other name
    /// (`PLUGIN_PERMISSION_DENIED`) and a link (`PLUGIN_PROTOCOL {reason: link}`). Streams with
    /// a zero time base denominator or a repeated index are `PLUGIN_OUTPUT_INVALID` (the
    /// session is closed).
    pub fn demuxer(&self, file: &str) -> Result<PluginDemuxer, JobError> {
        let open = DemuxOpen {
            file: file.to_owned(),
        };
        match self.call(CodecRequest::DemuxOpen(open), &[])?.0 {
            CodecOutput::DemuxOpened {
                session,
                container,
                streams,
            } => {
                let d = PluginDemuxer {
                    plugin: self.clone(),
                    session,
                    container,
                    streams,
                    ended: Ended::default(),
                    closed: false,
                };
                // A refused demuxer closes its session on drop.
                d.check_streams()?;
                Ok(d)
            }
            other => Err(unexpected(self, "demux.open", &other)),
        }
    }
}

impl PluginDemuxer {
    fn invalid(&self, what: String) -> JobError {
        helper_failed(&self.plugin.helper(), "PLUGIN_OUTPUT_INVALID", what)
    }

    fn check_streams(&self) -> Result<(), JobError> {
        for (n, s) in self.streams.iter().enumerate() {
            if s.time_base.den == 0 {
                let what = format!("demux.open: stream {} has a time base of x/0", s.index);
                return Err(self.invalid(what));
            }
            if self.streams[..n].iter().any(|t| t.index == s.index) {
                let what = format!("demux.open: stream {} is listed twice", s.index);
                return Err(self.invalid(what));
            }
        }
        Ok(())
    }

    /// The container, as the manifest's `demux` names it.
    pub fn container(&self) -> &str {
        &self.container
    }

    pub fn streams(&self) -> &[DemuxStream] {
        &self.streams
    }

    /// `demux.read {max}` (0: as many as one reply holds): the next packets, and whether the
    /// file ended. A packet of a stream `demux.open` did not list is `PLUGIN_OUTPUT_INVALID`.
    pub fn read(&mut self, max: u32) -> Result<(Vec<Packet>, bool), JobError> {
        self.ended.check(&self.plugin)?;
        let got = self.read_once(max);
        self.ended.keep(got)
    }

    fn read_once(&mut self, max: u32) -> Result<(Vec<Packet>, bool), JobError> {
        let request = CodecRequest::DemuxRead(DemuxRead {
            session: self.session,
            max,
        });
        let (out, payload) = self.plugin.call(request, &[])?;
        let (packets, eos) = packets_of(&self.plugin, "demux.read", out, &payload, max)?;
        if let Some(p) = packets
            .iter()
            .find(|p| !self.streams.iter().any(|s| s.index == p.info.stream))
        {
            let what = format!(
                "demux.read: a packet of stream {}, not listed",
                p.info.stream
            );
            return Err(self.invalid(what));
        }
        Ok((packets, eos))
    }

    /// `codec.close` of the demux session.
    pub fn close(mut self) -> Result<(), JobError> {
        self.closed = true;
        self.plugin.finish(self.session, true)
    }
}

impl Drop for PluginDemuxer {
    fn drop(&mut self) {
        if !self.closed {
            self.plugin.close_quietly(self.session);
        }
    }
}
