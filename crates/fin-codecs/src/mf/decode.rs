//! Media Foundation decoding (plan 6B-1 Task 6): one decoder MFT per track, given a D3D11
//! device on the compositor's adapter when it takes one (hardware decode through DXVA; the
//! picture is copied out of its texture through a staging texture), else decoding to system
//! memory, with a presentation-order queue in front so `receive` behaves like dav1d's.
//!
//! - **Samples** carry the packet's pts as their time; the MFT hands it back on the frame it
//!   decodes, in presentation order. H.264 and HEVC go as Annex B with the parameter sets
//!   before each keyframe (`format::Framing`).
//! - **Reorder depth** comes from the track's sample table, as for VideoToolbox: a frame
//!   leaves the queue once more than that many wait behind it, or at the end.
//! - **A seek** (`flush`) is `MFT_MESSAGE_COMMAND_FLUSH`: every buffered packet, frame and
//!   reference picture goes.
//! - **A lost device** (`DXGI_ERROR_DEVICE_REMOVED` and friends, a hardware MFT that will not
//!   start streaming) makes a new device and MFT, at most once a [`REBUILD_WINDOW`], and sends
//!   the packets since the last keyframe again; frames delivered before are dropped. A loss
//!   with no keyframe to restart from, or one too soon after the last rebuild, is
//!   `DECODE_FAILED`.
//! - **Cancel** is the caller's between packets: every call returns once its packet is in.

use std::collections::{BTreeMap, HashSet};
use std::time::{Duration, Instant};

use fin_container::VideoTrack;
use fin_core::CoreError;
use fin_media::{ColourTags, PixelFormat, Size, VideoCodec};
use serde_json::json;
use windows::Win32::Media::MediaFoundation::{
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
    MFMediaType_Video, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_COMMAND_FLUSH,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFVideoFormat_NV12, MFVideoFormat_P010,
    MFVideoInterlace_Progressive,
};

use super::format::{self, Framing};
use super::sys::{self, D3d, Hr, Layout, MediaType, Mfplat, Mft, Output};
use super::{Kind, choose};
use crate::config::DecoderConfig;
use crate::frame::{DecodedFrame, Plane};
use crate::registry::codec_name;
use crate::traits::{BackendId, VideoDecoder};

/// Packets kept for a replay after a lost device; beyond either bound there is none.
const REPLAY_PACKETS: usize = 600;
const REPLAY_BYTES: usize = 256 << 20;

/// The least time between two rebuilds of a lost device.
pub(crate) const REBUILD_WINDOW: Duration = Duration::from_secs(60);

/// The deepest reorder queue (H.264 and HEVC hold at most 16 pictures).
const MAX_DEPTH: usize = 16;

/// The packets since the last keyframe, for a replay: bytes, pts, keyframe.
#[derive(Default)]
struct History {
    packets: Vec<(Vec<u8>, i64, bool)>,
    bytes: usize,
    /// The first packet kept was a keyframe and nothing was dropped since.
    whole: bool,
}

impl History {
    fn push(&mut self, data: &[u8], pts: i64, key: bool) {
        if key {
            *self = History {
                whole: true,
                ..History::default()
            };
        }
        if !self.whole {
            return;
        }
        self.bytes += data.len();
        self.packets.push((data.to_vec(), pts, key));
        if self.packets.len() > REPLAY_PACKETS || self.bytes > REPLAY_BYTES {
            *self = History::default();
        }
    }
}

/// The track's sync samples by composition time.
struct SyncTable(Vec<(i64, bool)>);

impl SyncTable {
    fn key(&self, pts: i64) -> Option<bool> {
        let i = self.0.binary_search_by_key(&pts, |e| e.0).ok()?;
        Some(self.0[i].1)
    }
}

/// The reorder depth and the sync table, from one pass in presentation order.
fn samples(t: &VideoTrack) -> (usize, SyncTable) {
    let mut order: Vec<(i64, u32, bool)> = (0..t.sample_count())
        .filter_map(|d| t.sample(d).map(|s| (s.cts, d as u32, s.keyframe)))
        .collect();
    order.sort_unstable();
    let (mut furthest, mut depth) = (0usize, 0usize);
    for (p, &(_, d, _)) in order.iter().enumerate() {
        furthest = furthest.max(d as usize);
        depth = depth.max(furthest.saturating_sub(p));
    }
    let sync = SyncTable(order.into_iter().map(|(c, _, k)| (c, k)).collect());
    (depth.min(MAX_DEPTH), sync)
}

/// What a session is made from (kept for a rebuild).
#[derive(Clone)]
struct Spec {
    kind: Kind,
    codec: VideoCodec,
    coded: Size,
    p010: bool,
    luid: Option<u64>,
}

/// A live MFT with its device (the MFT first, so it drops before the device it uses).
struct Session {
    mft: Mft,
    d3d: Option<D3d>,
    layout: Layout,
    colour: ColourTags,
}

/// `DECODE_FAILED {reason: pixelFormat}`: the MFT offers no NV12/P010 output.
fn no_format(backend: &str) -> CoreError {
    CoreError::new(
        "DECODE_FAILED",
        "Media Foundation's decoder offers no NV12 or P010 output",
    )
    .with_details(json!({ "backend": backend, "reason": "pixelFormat" }))
}

impl Session {
    fn open(mf: &Mfplat, s: &Spec) -> Result<Session, CoreError> {
        let name = s.kind.name();
        let codec = codec_name(s.codec);
        let found = choose(mf, s.kind, s.codec, s.luid)?;
        let open_hr = |hr: Hr| {
            CoreError::new(
                "DECODE_FAILED",
                "Media Foundation could not start a decoder",
            )
            .with_details(json!({ "backend": name, "codec": codec, "hresult": hr }))
        };
        let mft = Mft::activate(&found.activate).map_err(open_hr)?;
        // A device on the compositor's adapter when the MFT takes one; else system memory.
        let d3d = match mft.d3d11_aware() {
            true => D3d::on(mf, s.luid)
                .ok()
                .filter(|d| mft.set_device(d).is_ok()),
            false => None,
        };
        if s.kind == Kind::Hw && d3d.is_none() {
            return Err(open_hr(windows::Win32::Foundation::E_NOINTERFACE.0));
        }
        let subtype = format::subtype(s.codec).expect("checked by choose");
        let input = MediaType::new(mf).map_err(open_hr)?;
        (|| {
            input.set_guid(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            input.set_guid(&MF_MT_SUBTYPE, &subtype)?;
            input.set_video(s.coded.width, s.coded.height, (0, 0))?;
            input.set_u32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
        })()
        .map_err(open_hr)?;
        mft.set_input(&input).map_err(open_hr)?;
        let mut session = Session {
            mft,
            d3d,
            layout: Layout {
                stride: 0,
                rows_alloc: 0,
            },
            colour: ColourTags::default(),
        };
        session.negotiate(s.p010, name)?;
        for m in [
            MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_START_OF_STREAM,
        ] {
            session.mft.message(m).map_err(open_hr)?;
        }
        Ok(session)
    }

    /// Sets the NV12 (8-bit) or P010 (10-bit) output the MFT offers and reads its layout and
    /// colour (again after `MF_E_TRANSFORM_STREAM_CHANGE`).
    fn negotiate(&mut self, p010: bool, backend: &str) -> Result<(), CoreError> {
        let want = if p010 {
            MFVideoFormat_P010
        } else {
            MFVideoFormat_NV12
        };
        let ty = (0..64)
            .map_while(|i| self.mft.output_type(i))
            .find(|t| t.guid(&MF_MT_SUBTYPE) == Some(want))
            .ok_or_else(|| no_format(backend))?;
        self.mft.set_output(&ty).map_err(|hr| {
            CoreError::new(
                "DECODE_FAILED",
                "Media Foundation refused its own output type",
            )
            .with_details(json!({ "backend": backend, "hresult": hr }))
        })?;
        let cur = self.mft.current_output().unwrap_or(ty);
        let (w, h) = cur.pair(&MF_MT_FRAME_SIZE).unwrap_or((0, 0));
        let bps = if p010 { 2 } else { 1 };
        let stride = (cur
            .u32(&MF_MT_DEFAULT_STRIDE)
            .map(|s| (s as i32).unsigned_abs() as usize))
        .filter(|&s| s > 0)
        .unwrap_or(w as usize * bps);
        self.layout = Layout {
            stride,
            rows_alloc: h,
        };
        self.colour = format::colour(
            cur.u32(&MF_MT_VIDEO_PRIMARIES),
            cur.u32(&MF_MT_TRANSFER_FUNCTION),
            cur.u32(&MF_MT_YUV_MATRIX),
            cur.u32(&MF_MT_VIDEO_NOMINAL_RANGE),
        );
        Ok(())
    }
}

pub(crate) struct MfDecoder {
    mf: &'static Mfplat,
    spec: Spec,
    session: Session,
    framing: Framing,
    depth: usize,
    sync: SyncTable,
    /// Packets sent since the last flush (the `frame` of an error).
    sent: u64,
    /// Decoded frames by pts, the earliest first out.
    ready: BTreeMap<i64, DecodedFrame>,
    /// Pts of frames given out since the last keyframe was sent (a replay drops them).
    given: HashSet<i64>,
    history: History,
    rebuilt: Option<Instant>,
    rebuild_window: Duration,
    finished: bool,
    /// Test hook: the next packet finds the device lost.
    lose_next: bool,
    sessions: u64,
}

/// The decoder for `cfg.track` on the `kind` of MFT.
pub(crate) fn open(cfg: &DecoderConfig, kind: Kind) -> Result<MfDecoder, CoreError> {
    let t = cfg.track;
    let codec = t.params.codec;
    let name = codec_name(codec);
    let mf = sys::startup().map_err(|m| super::missing(&name, m))?;
    let pixels = t.coded.width as u64 * t.coded.height as u64;
    if pixels > cfg.max_pixels as u64 {
        return Err(CoreError::new(
            "DECODE_FAILED",
            "the picture is larger than this decoder takes",
        )
        .with_details(json!({ "backend": kind.name(), "reason": "maxPixels", "pixels": pixels })));
    }
    let spec = Spec {
        kind,
        codec,
        coded: t.coded,
        p010: t.params.bit_depth > 8,
        luid: cfg.adapter.and_then(|a| a.luid),
    };
    let session = Session::open(mf, &spec)?;
    let framing = Framing::of(codec, &t.config, kind.name())?;
    let (depth, sync) = samples(t);
    Ok(MfDecoder {
        mf,
        spec,
        session,
        framing,
        depth,
        sync,
        sent: 0,
        ready: BTreeMap::new(),
        given: HashSet::new(),
        history: History::default(),
        rebuilt: None,
        rebuild_window: REBUILD_WINDOW,
        finished: false,
        lose_next: false,
        sessions: 1,
    })
}

/// `DXGI_ERROR_DEVICE_REMOVED`, what the test hook reports.
const DEVICE_REMOVED: Hr = 0x887A_0005_u32 as i32;

impl MfDecoder {
    fn name(&self) -> &'static str {
        self.spec.kind.name()
    }

    /// Pulls every frame the MFT has ready into the queue.
    fn drain(&mut self) -> Result<(), Hr> {
        loop {
            match self.session.mft.output(self.mf)? {
                Output::NeedMore => return Ok(()),
                Output::StreamChange => self
                    .session
                    .negotiate(self.spec.p010, self.name())
                    .map_err(|_| windows::Win32::Foundation::E_UNEXPECTED.0)?,
                Output::Sample(s) => {
                    let f = self.picture(&s)?;
                    if self.given.contains(&f.pts) {
                        continue; // a replayed packet's frame, given out before the loss
                    }
                    self.ready.insert(f.pts, f);
                }
            }
        }
    }

    fn picture(
        &self,
        s: &windows::Win32::Media::MediaFoundation::IMFSample,
    ) -> Result<DecodedFrame, Hr> {
        let pts = sys::time(s).ok_or(windows::Win32::Foundation::E_UNEXPECTED.0)?;
        let Size {
            width: w,
            height: h,
        } = self.spec.coded;
        let bps = if self.spec.p010 { 2 } else { 1 };
        let (y_bytes, uv_bytes) = (w as usize * bps, 2 * w.div_ceil(2) as usize * bps);
        let (y, uv, tex) = sys::planes(
            s,
            self.session.d3d.as_ref(),
            self.session.layout,
            y_bytes,
            uv_bytes,
            h,
        )?;
        let format = if self.spec.p010 {
            PixelFormat::P010
        } else {
            PixelFormat::Nv12
        };
        Ok(DecodedFrame {
            pts,
            format,
            size: self.spec.coded,
            planes: [
                Plane {
                    data: y,
                    stride: y_bytes,
                    width: w,
                    height: h,
                },
                Plane {
                    data: uv,
                    stride: uv_bytes,
                    width: w.div_ceil(2),
                    height: h.div_ceil(2),
                },
                Plane {
                    data: Vec::new(),
                    stride: 0,
                    width: 0,
                    height: 0,
                },
            ],
            colour: self.session.colour,
            hw: tex,
            tone_mapped: None,
        })
    }

    /// Sends one packet's bytes, giving the MFT's output room when it asks.
    fn feed(&mut self, data: &[u8], pts: i64, key: bool) -> Result<(), Hr> {
        sys::startup().map_err(|m| m.0)?;
        if std::mem::take(&mut self.lose_next) {
            return Err(DEVICE_REMOVED);
        }
        let bytes = self
            .framing
            .packet(data, key)
            .ok_or(windows::Win32::Foundation::E_INVALIDARG.0)?;
        let s = sys::input(self.mf, &bytes, pts, 0, key)?;
        while !self.session.mft.input(&s)? {
            self.drain()?;
        }
        self.drain()
    }

    /// A new device and MFT, fed the packets since the last keyframe.
    fn recover(&mut self, hr: Hr) -> Result<(), CoreError> {
        let frame = self.sent.saturating_sub(1);
        let soon = self
            .rebuilt
            .is_some_and(|t| t.elapsed() < self.rebuild_window);
        if !self.history.whole || soon {
            return Err(format::decode_failed(self.name(), hr, frame));
        }
        self.session = Session::open(self.mf, &self.spec)?;
        self.sessions += 1;
        self.rebuilt = Some(Instant::now());
        let packets = std::mem::take(&mut self.history.packets);
        let mut result = Ok(());
        for (data, pts, key) in &packets {
            if let Err(e) = self.feed(data, *pts, *key) {
                result = Err(format::decode_failed(self.name(), e, frame));
                break;
            }
        }
        self.history.packets = packets;
        result
    }

    fn fail(&mut self, hr: Hr) -> Result<(), CoreError> {
        if sys::device_lost(hr) || self.session.d3d.as_ref().is_some_and(|d| d.removed() != 0) {
            return self.recover(hr);
        }
        Err(format::decode_failed(
            self.name(),
            hr,
            self.sent.saturating_sub(1),
        ))
    }

    /// The LUID of the adapter this decoder's D3D11 device is on (`None`: system memory).
    #[cfg(feature = "testing")]
    pub(crate) fn device_luid(&self) -> Option<u64> {
        self.session.d3d.as_ref().and_then(|d| d.device_luid().ok())
    }

    #[cfg(feature = "testing")]
    pub(crate) fn lose_device_next(&mut self) {
        self.lose_next = true;
    }

    #[cfg(feature = "testing")]
    pub(crate) fn sessions_made(&self) -> u64 {
        self.sessions
    }

    #[cfg(feature = "testing")]
    pub(crate) fn set_rebuild_window(&mut self, w: Duration) {
        self.rebuild_window = w;
    }
}

impl VideoDecoder for MfDecoder {
    fn send(&mut self, data: &[u8], pts: i64) -> Result<(), CoreError> {
        self.finished = false;
        let key = self
            .sync
            .key(pts)
            .unwrap_or_else(|| self.framing.is_key(data));
        if key {
            self.given.clear();
        }
        self.sent += 1;
        self.history.push(data, pts, key);
        match self.feed(data, pts, key) {
            Ok(()) => Ok(()),
            Err(hr) => self.fail(hr),
        }
    }

    fn receive(&mut self) -> Result<Option<DecodedFrame>, CoreError> {
        if self.ready.len() > self.depth || (self.finished && !self.ready.is_empty()) {
            let (pts, f) = self.ready.pop_first().expect("not empty");
            self.given.insert(pts);
            return Ok(Some(f));
        }
        Ok(None)
    }

    fn finish(&mut self) -> Result<(), CoreError> {
        let end = |d: &mut MfDecoder| -> Result<(), Hr> {
            sys::startup().map_err(|m| m.0)?;
            d.session.mft.message(MFT_MESSAGE_NOTIFY_END_OF_STREAM)?;
            d.session.mft.message(MFT_MESSAGE_COMMAND_DRAIN)?;
            d.drain()
        };
        if let Err(hr) = end(self) {
            self.fail(hr)?;
            // Rebuilt and replayed: drain the new session in turn (the window bounds this).
            end(self).map_err(|hr| format::decode_failed(self.name(), hr, self.sent))?;
        }
        self.finished = true;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CoreError> {
        let name = crate::registry::codec_name(self.spec.codec);
        sys::startup().map_err(|m| super::missing(&name, m))?;
        let flushed = self
            .session
            .mft
            .message(MFT_MESSAGE_COMMAND_FLUSH)
            .and_then(|()| self.session.mft.message(MFT_MESSAGE_NOTIFY_START_OF_STREAM));
        if let Err(hr) = flushed {
            // A session that cannot flush is made again (no window spent: a seek, not a loss).
            if !sys::device_lost(hr) {
                return Err(format::decode_failed(self.name(), hr, self.sent));
            }
            self.session = Session::open(self.mf, &self.spec)?;
            self.sessions += 1;
        }
        self.ready.clear();
        self.given.clear();
        self.history = History::default();
        self.finished = false;
        self.sent = 0;
        Ok(())
    }

    fn backend(&self) -> BackendId {
        BackendId(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_from_the_last_keyframe() {
        let mut h = History::default();
        h.push(b"p", 0, false);
        assert!(!h.whole && h.packets.is_empty());
        h.push(b"k", 1, true);
        h.push(b"p", 2, false);
        assert_eq!(h.packets.len(), 2);
        h.push(b"k", 3, true);
        assert_eq!(h.packets.len(), 1);
        for i in 0..REPLAY_PACKETS {
            h.push(b"p", 4 + i as i64, false);
        }
        assert!(!h.whole && h.packets.is_empty());
    }

    #[test]
    fn the_sample_tables_sync_flag_wins() {
        let t = SyncTable(vec![(0, true), (512, false), (1024, true)]);
        assert_eq!(t.key(0), Some(true));
        assert_eq!(t.key(512), Some(false));
        assert_eq!(t.key(7), None);
    }
}
