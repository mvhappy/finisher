//! A demux session over the job's one source file (`media:file`): `demux.open` names the file's
//! read grant, which the helper alone opens; `demux.read` brings its packets out of the helper's
//! ring.

use fin_jobs::JobError;
use fin_plugin_api::protocol::codec::{
    CodecOutput, CodecRequest, DemuxOpen, DemuxRead, DemuxStream,
};

use super::encode::packets_of;
use super::{CodecPlugin, Packet, unexpected};

/// An open demuxer of the helper's; closed by [`PluginDemuxer::close`] or its drop.
pub struct PluginDemuxer {
    plugin: CodecPlugin,
    session: u32,
    container: String,
    streams: Vec<DemuxStream>,
    closed: bool,
}

impl CodecPlugin {
    /// `demux.open {file}`: `file` is the name of the job's read grant of its source file (as
    /// 5C named it, `in/…`), never a path; the helper refuses any other name
    /// (`PLUGIN_PERMISSION_DENIED`) and a link (`PLUGIN_PROTOCOL {reason: link}`).
    pub fn demuxer(&self, file: &str) -> Result<PluginDemuxer, JobError> {
        let open = DemuxOpen {
            file: file.to_owned(),
        };
        match self.call(CodecRequest::DemuxOpen(open), &[])?.0 {
            CodecOutput::DemuxOpened {
                session,
                container,
                streams,
            } => Ok(PluginDemuxer {
                plugin: self.clone(),
                session,
                container,
                streams,
                closed: false,
            }),
            other => Err(unexpected(self, "demux.open", &other)),
        }
    }
}

impl PluginDemuxer {
    /// The container, as the manifest's `demux` names it.
    pub fn container(&self) -> &str {
        &self.container
    }

    pub fn streams(&self) -> &[DemuxStream] {
        &self.streams
    }

    /// `demux.read {max}` (0: as many as one reply holds): the next packets, and whether the
    /// file ended.
    pub fn read(&mut self, max: u32) -> Result<(Vec<Packet>, bool), JobError> {
        let request = CodecRequest::DemuxRead(DemuxRead {
            session: self.session,
            max,
        });
        let (out, payload) = self.plugin.call(request, &[])?;
        packets_of(&self.plugin, "demux.read", out, &payload, max)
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
