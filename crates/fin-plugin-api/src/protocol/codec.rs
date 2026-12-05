//! The process codec backend's protocol (pl §10.1, media §6.5; plan 8H Task 28): the media
//! worker is the client, the codec plugin the job's sibling helper (`fin-jobs`
//! `HelperKind::Codec`). Nothing of it crosses the stdio envelope: requests and replies, packets
//! and frames all go through two `fin-shm` rings in the job's `out/`, which 5C creates at their
//! final size:
//! - [`request_ring_name`] (one slot, written by the worker, read by the helper);
//! - [`reply_ring_name`] (two slots, written by the helper: [`ALIVE_SLOT`] holds a counter it
//!   bumps every [`ALIVE_MS`], [`REPLY_SLOT`] its replies).
//!
//! **Lockstep.** The worker writes one request and waits for its reply before the next, so a
//! slot is never rewritten before it was read and a ring holds nothing once a reply is read: a
//! reply releases both slots. Each request carries the client's `epoch` and a rising `id`; the
//! reply echoes both, so a request or reply left in a reused ring by an earlier attempt is never
//! taken for the current one.
//!
//! **A message** ([`encode_message`], [`decode_message`]) is a slot's payload: a little-endian
//! `u32` header length, the JSON header ([`RequestHeader`] or [`ReplyHeader`]), then the binary
//! payload: the items' bytes back to back in the order the header lists them, each item's
//! length its `bytes` ([`payload_matches`]). `codec.open` carries the stream's extradata.
//!
//! **Methods** ([`CodecRequest`]): `codec.open {kind, stream, config}` → `{session, caps}`;
//! in a decode session `codec.packets {session, packets}` sends packets and `codec.frames
//! {session, max}` reads frames, in an encode session `codec.frames {session, frames}` sends
//! frames and `codec.packets {session, max}` reads packets; `codec.flush {session}` asks for
//! everything held (the reads then end with `eos`); `codec.close {session}` ends any session;
//! `demux.open {file}` opens the job's one granted source file (`media:file`, the name of its
//! read grant, never a path) and `demux.read {session, max}` reads its packets.
//!
//! Requests (host → plugin) ignore unknown fields; replies (plugin → host) refuse them.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::manifest::CodecChroma;
use crate::protocol::PluginError;

/// The protocol's version, sent as [`RequestHeader::v`].
pub const CODEC_PROTOCOL: u32 = 1;
/// Slots of the request ring.
pub const REQUEST_SLOTS: u32 = 1;
/// The request ring's slot.
pub const REQUEST_SLOT: u32 = 0;
/// Slots of the reply ring.
pub const REPLY_SLOTS: u32 = 2;
/// The reply ring's liveness slot: an 8-byte little-endian counter.
pub const ALIVE_SLOT: u32 = 0;
/// The reply ring's reply slot.
pub const REPLY_SLOT: u32 = 1;
/// How often a helper bumps its liveness counter, in milliseconds.
pub const ALIVE_MS: u64 = 100;
/// A liveness counter that has not moved for this long, in milliseconds, is a helper that is
/// gone (crashed, killed or frozen).
pub const ALIVE_STALE_MS: u64 = 1500;
/// The largest JSON header of a message, in bytes.
pub const MAX_HEADER_BYTES: u32 = 256 * 1024;
/// The smallest slot a ring may have: room for a header and a payload.
pub const MIN_SLOT_BYTES: u64 = 64 * 1024;

/// The request ring of helper `id`, as the name of its job file.
pub fn request_ring_name(helper: &str) -> String {
    format!("out/codec-{helper}.requests")
}

/// The reply ring of helper `id`, as the name of its job file.
pub fn reply_ring_name(helper: &str) -> String {
    format!("out/codec-{helper}.replies")
}

/// What a codec session does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum CodecKind {
    Decode,
    Encode,
}

/// A rational time base: one tick is `num / den` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimeBase {
    pub num: u32,
    pub den: u32,
}

/// A frame's pixel layout in a ring: planes back to back, rows unpadded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FrameFormat {
    /// One 8-bit plane.
    Gray8,
    /// 8-bit 4:2:0, three planes.
    Yuv420p,
    /// 10-bit 4:2:0 in 16-bit little-endian samples, three planes.
    Yuv420p10,
    /// 8-bit 4:2:0, a luma plane and an interleaved chroma plane.
    Nv12,
    /// 8-bit RGBA, one plane.
    Rgba8,
}

impl FrameFormat {
    /// The bytes of one `width × height` frame, or `None` on overflow or an odd 4:2:0 size.
    pub fn frame_bytes(self, width: u32, height: u32) -> Option<u64> {
        let (w, h) = (u64::from(width), u64::from(height));
        let luma = w.checked_mul(h)?;
        let chroma = |sample: u64| {
            (w % 2 == 0 && h % 2 == 0).then(|| (luma / 4).checked_mul(2)?.checked_mul(sample))?
        };
        match self {
            FrameFormat::Gray8 => Some(luma),
            FrameFormat::Rgba8 => luma.checked_mul(4),
            FrameFormat::Yuv420p | FrameFormat::Nv12 => luma.checked_add(chroma(1)?),
            FrameFormat::Yuv420p10 => luma.checked_mul(2)?.checked_add(chroma(2)?),
        }
    }
}

/// The stream a session decodes or encodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecStream {
    /// As the manifest names it (`h264`, `hevc`, `vp9`).
    pub codec: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    pub bit_depth: u8,
    pub chroma: CodecChroma,
    pub width: u32,
    pub height: u32,
    pub time_base: TimeBase,
    /// The frames' layout in the ring.
    pub format: FrameFormat,
    /// The codec's extradata (`avcC`, `hvcC`) in the payload, in bytes.
    #[serde(default)]
    pub extradata: u32,
}

/// `codec.open`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecOpen {
    pub kind: CodecKind,
    pub stream: CodecStream,
    /// The backend's own settings (an encoder's rate control and GOP), passed through.
    #[serde(default)]
    pub config: Map<String, Value>,
}

/// What an open session does, as the backend reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodecCaps {
    /// Inputs it may hold before its first output (a decoder's reorder depth, an encoder's
    /// lookahead).
    #[serde(default)]
    pub delay: u32,
    /// Its decoded frames are bit-exact.
    #[serde(default)]
    pub bit_exact: bool,
}

/// One packet's metadata; its bytes are in the payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PacketInfo {
    pub bytes: u32,
    pub pts: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dts: Option<i64>,
    #[serde(default)]
    pub duration: u32,
    #[serde(default)]
    pub keyframe: bool,
    /// The demuxed stream's index (`demux.read`); 0 otherwise.
    #[serde(default)]
    pub stream: u32,
}

/// One frame's metadata; its bytes are in the payload, in the session's [`FrameFormat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FrameInfo {
    pub bytes: u32,
    pub pts: i64,
    #[serde(default)]
    pub duration: u32,
    /// Sent to an encoder: force a key frame here. Read from a decoder: a key frame.
    #[serde(default)]
    pub keyframe: bool,
}

/// `codec.packets`: packets in (`packets`, decode) or out (`max`, encode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecPackets {
    pub session: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub packets: Vec<PacketInfo>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max: u32,
}

/// `codec.frames`: frames out (`max`, decode) or in (`frames`, encode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecFrames {
    pub session: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<FrameInfo>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub max: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// `codec.flush` and `codec.close`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodecSession {
    pub session: u32,
}

/// `demux.open`: the name of the job's read grant of its one source file (`media:file`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DemuxOpen {
    pub file: String,
}

/// `demux.read`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DemuxRead {
    pub session: u32,
    pub max: u32,
}

/// A request, by method.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "method", content = "params")]
pub enum CodecRequest {
    #[serde(rename = "codec.open")]
    Open(CodecOpen),
    #[serde(rename = "codec.packets")]
    Packets(CodecPackets),
    #[serde(rename = "codec.frames")]
    Frames(CodecFrames),
    #[serde(rename = "codec.flush")]
    Flush(CodecSession),
    #[serde(rename = "codec.close")]
    Close(CodecSession),
    #[serde(rename = "demux.open")]
    DemuxOpen(DemuxOpen),
    #[serde(rename = "demux.read")]
    DemuxRead(DemuxRead),
}

impl CodecRequest {
    /// The wire method.
    pub fn method(&self) -> &'static str {
        match self {
            CodecRequest::Open(_) => "codec.open",
            CodecRequest::Packets(_) => "codec.packets",
            CodecRequest::Frames(_) => "codec.frames",
            CodecRequest::Flush(_) => "codec.flush",
            CodecRequest::Close(_) => "codec.close",
            CodecRequest::DemuxOpen(_) => "demux.open",
            CodecRequest::DemuxRead(_) => "demux.read",
        }
    }

    /// The bytes its payload must hold.
    pub fn payload_bytes(&self) -> u64 {
        match self {
            CodecRequest::Open(o) => u64::from(o.stream.extradata),
            CodecRequest::Packets(p) => sum(p.packets.iter().map(|p| p.bytes)),
            CodecRequest::Frames(f) => sum(f.frames.iter().map(|f| f.bytes)),
            _ => 0,
        }
    }
}

/// A request's header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RequestHeader {
    /// [`CODEC_PROTOCOL`].
    pub v: u32,
    pub epoch: u64,
    pub id: u64,
    pub request: CodecRequest,
}

/// A demuxed stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DemuxStream {
    pub index: u32,
    pub codec: String,
    pub time_base: TimeBase,
}

/// What a request answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "t",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum CodecOutput {
    /// `codec.open`.
    Opened { session: u32, caps: CodecCaps },
    /// `demux.open`.
    DemuxOpened {
        session: u32,
        container: String,
        streams: Vec<DemuxStream>,
    },
    /// Inputs taken (`codec.packets` to a decoder, `codec.frames` to an encoder).
    Accepted { count: u32 },
    /// Packets read (`codec.packets` from an encoder, `demux.read`), in the payload; `eos` once
    /// nothing more will come.
    Packets { packets: Vec<PacketInfo>, eos: bool },
    /// Frames read from a decoder, in the payload; `eos` once nothing more will come.
    Frames { frames: Vec<FrameInfo>, eos: bool },
    /// `codec.flush`, `codec.close`.
    Done {},
}

impl CodecOutput {
    /// The bytes its payload must hold.
    pub fn payload_bytes(&self) -> u64 {
        match self {
            CodecOutput::Packets { packets, .. } => sum(packets.iter().map(|p| p.bytes)),
            CodecOutput::Frames { frames, .. } => sum(frames.iter().map(|f| f.bytes)),
            _ => 0,
        }
    }
}

/// A reply's header: `result` or `error`, never both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReplyHeader {
    pub epoch: u64,
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<CodecOutput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<PluginError>,
}

fn sum(it: impl Iterator<Item = u32>) -> u64 {
    it.map(u64::from).sum()
}

/// Whether `payload` holds exactly the bytes `expected` declares.
pub fn payload_matches(expected: u64, payload: &[u8]) -> bool {
    payload.len() as u64 == expected
}

/// Why a slot is not a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FramingError(pub String);

impl std::fmt::Display for FramingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The bytes a message of `header` and a `payload` of `payload_len` bytes takes in a slot.
pub fn message_bytes(header: &[u8], payload_len: u64) -> u64 {
    4 + header.len() as u64 + payload_len
}

/// The room the header of a message that holds `count` items keeps besides the items: the
/// method, ids and flags. A sender budgets an item at [`item_header_bytes`] of its metadata.
pub const HEADER_BASE_BYTES: u64 = 1024;

/// The bytes an item's metadata takes in a header's JSON (with its separator). A sender stops
/// adding items to a message once [`HEADER_BASE_BYTES`] and its items' would pass
/// [`MAX_HEADER_BYTES`], whatever room the slot still has.
pub fn item_header_bytes(info: &impl Serialize) -> u64 {
    serde_json::to_vec(info).map_or(u64::from(MAX_HEADER_BYTES), |v| v.len() as u64 + 1)
}

/// The longest message a [`bounded_error`] keeps, in bytes.
pub const MAX_ERROR_MESSAGE: usize = 4096;
/// The deepest `details` a [`bounded_error`] keeps (the object itself is level 1), far below
/// `serde_json`'s recursion limit, so the reply always decodes.
pub const MAX_ERROR_DEPTH: usize = 32;

/// Whether every value in `details` is at most `max` levels deep, checked without recursion.
fn shallow(details: &Map<String, Value>, max: usize) -> bool {
    let mut stack: Vec<(&Value, usize)> = details.values().map(|v| (v, 2)).collect();
    while let Some((v, depth)) = stack.pop() {
        match v {
            Value::Array(a) if depth < max => stack.extend(a.iter().map(|x| (x, depth + 1))),
            Value::Object(o) if depth < max => stack.extend(o.values().map(|x| (x, depth + 1))),
            Value::Array(a) if !a.is_empty() => return false,
            Value::Object(o) if !o.is_empty() => return false,
            _ => {}
        }
    }
    true
}

/// `e` in a form whose reply always fits a header: its code, its message cut to
/// [`MAX_ERROR_MESSAGE`] bytes, its fix cut alike, and its details only when they are small
/// and at most [`MAX_ERROR_DEPTH`] deep (else `{truncated: true}`). A helper sends every error
/// through it, so an ordinary backend error never ends the helper nor breaks the client's link.
pub fn bounded_error(e: PluginError) -> PluginError {
    fn cut(s: String, max: usize) -> String {
        if s.len() <= max {
            return s;
        }
        let mut end = max;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &s[..end])
    }
    let small = shallow(&e.details, MAX_ERROR_DEPTH)
        && serde_json::to_vec(&e.details).is_ok_and(|v| v.len() <= MAX_ERROR_MESSAGE);
    let mut details = if small { e.details } else { Map::new() };
    if !small {
        details.insert("truncated".into(), Value::Bool(true));
    }
    PluginError {
        code: cut(e.code, 64),
        message: cut(e.message, MAX_ERROR_MESSAGE),
        details,
        fix: e.fix.map(|f| cut(f, MAX_ERROR_MESSAGE)),
    }
}

/// The JSON header of `header`, checked against [`MAX_HEADER_BYTES`].
pub fn encode_header(header: &impl Serialize) -> Result<Vec<u8>, FramingError> {
    let json = serde_json::to_vec(header).map_err(|e| FramingError(e.to_string()))?;
    if json.len() > MAX_HEADER_BYTES as usize {
        return Err(FramingError(format!(
            "a header of {} bytes is over {MAX_HEADER_BYTES}",
            json.len()
        )));
    }
    Ok(json)
}

/// Writes a message (the header's length, the header, the payload's parts) into `out`, which
/// must be [`message_bytes`] long.
pub fn encode_message(header: &[u8], payload: &[&[u8]], out: &mut [u8]) {
    let (len, rest) = out.split_at_mut(4);
    len.copy_from_slice(&(header.len() as u32).to_le_bytes());
    let (head, mut rest) = rest.split_at_mut(header.len());
    head.copy_from_slice(header);
    for part in payload {
        let (dst, tail) = rest.split_at_mut(part.len());
        dst.copy_from_slice(part);
        rest = tail;
    }
}

/// A slot's header and payload.
pub fn decode_message<'a, H: Deserialize<'a>>(
    slot: &'a [u8],
) -> Result<(H, &'a [u8]), FramingError> {
    let Some((len, rest)) = slot.split_first_chunk::<4>() else {
        return Err(FramingError("a message shorter than its length".into()));
    };
    let len = u32::from_le_bytes(*len);
    if len > MAX_HEADER_BYTES || len as usize > rest.len() {
        return Err(FramingError(format!(
            "a header of {len} bytes in a message of {}",
            slot.len()
        )));
    }
    let (json, payload) = rest.split_at(len as usize);
    let header = serde_json::from_slice(json).map_err(|e| FramingError(e.to_string()))?;
    Ok((header, payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_message_round_trips_and_refuses_a_bad_length() {
        let header = RequestHeader {
            v: CODEC_PROTOCOL,
            epoch: 7,
            id: 1,
            request: CodecRequest::Packets(CodecPackets {
                session: 2,
                packets: vec![PacketInfo {
                    bytes: 3,
                    pts: 0,
                    dts: None,
                    duration: 1,
                    keyframe: true,
                    stream: 0,
                }],
                max: 0,
            }),
        };
        let json = encode_header(&header).unwrap();
        let mut slot = vec![0; message_bytes(&json, 3) as usize];
        encode_message(&json, &[b"ab", b"c"], &mut slot);
        let (back, payload): (RequestHeader, _) = decode_message(&slot).unwrap();
        assert_eq!(back, header);
        assert_eq!(payload, b"abc");
        assert!(payload_matches(back.request.payload_bytes(), payload));
        slot[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(decode_message::<RequestHeader>(&slot).is_err());
    }

    #[test]
    fn the_wire_shape_is_tagged_by_method_and_replies_refuse_unknown_fields() {
        let open = CodecRequest::DemuxOpen(DemuxOpen {
            file: "in/source".into(),
        });
        assert_eq!(
            serde_json::to_value(&open).unwrap(),
            json!({ "method": "demux.open", "params": { "file": "in/source" } })
        );
        let reply = json!({ "epoch": 1, "id": 2, "result": { "t": "done", "extra": 1 } });
        assert!(serde_json::from_value::<ReplyHeader>(reply).is_err());
        assert_eq!(FrameFormat::Yuv420p.frame_bytes(4, 2), Some(12));
        assert_eq!(FrameFormat::Yuv420p.frame_bytes(3, 2), None);
    }

    #[test]
    fn a_bounded_error_always_encodes() {
        let mut e = PluginError::new("PLUGIN_COMMAND_FAILED", "é".repeat(400_000));
        e.details
            .insert("blob".into(), Value::String("x".repeat(400_000)));
        let reply = ReplyHeader {
            epoch: 1,
            id: 2,
            result: None,
            error: Some(e.clone()),
        };
        assert!(encode_header(&reply).is_err());
        let b = bounded_error(e);
        assert_eq!(b.code, "PLUGIN_COMMAND_FAILED");
        assert!(b.message.len() <= MAX_ERROR_MESSAGE + 3);
        assert_eq!(
            b.details,
            json!({ "truncated": true }).as_object().cloned().unwrap()
        );
        let reply = ReplyHeader {
            error: Some(b),
            ..reply
        };
        assert!(encode_header(&reply).is_ok());
        // Small details are kept; deep ones (small in bytes) are not, so the reply decodes.
        let small = PluginError::new("X", "m").with("file", "in/a");
        assert_eq!(bounded_error(small.clone()), small);
        let mut deep = Value::Null;
        for _ in 0..200 {
            deep = Value::Array(vec![deep]);
        }
        let b = bounded_error(PluginError::new("X", "m").with("deep", deep.clone()));
        assert_eq!(b.details["truncated"], true);
        let reply = ReplyHeader {
            epoch: 1,
            id: 2,
            result: None,
            error: Some(b),
        };
        let json = encode_header(&reply).unwrap();
        assert!(serde_json::from_slice::<ReplyHeader>(&json).is_ok());
        let mut at_limit = Value::Null;
        for _ in 0..MAX_ERROR_DEPTH - 2 {
            at_limit = Value::Array(vec![at_limit]);
        }
        let kept = PluginError::new("X", "m").with("d", at_limit);
        assert_eq!(bounded_error(kept.clone()), kept);
    }
}
